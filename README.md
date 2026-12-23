# Rhumb

把 CSV / Excel 中的经纬度数据转换为 Shapefile 或 File GDB 点要素的命令行工具。

## 用法

```
rhumb -i input_path -d output_directory -n output_name [-ics <input_coordinate_system>] [-ocs <output_coordinate_system>] [-seq <sequence_field>] [-lng <longitude_field>] [-lat <latitude_field>] [-o <y|n>]
```

| 参数 | 说明 |
| --- | --- |
| `-i` | 输入文件（CSV / XLS / XLSX），必需 |
| `-d` | 输出文件夹，或以 `.gdb` 结尾的文件地理数据库路径，必需 |
| `-n` | 输出文件名，必需 |
| `-ics` | 输入坐标系，默认 WGS84；可写 `WGS84`、`CGCS2000`、EPSG 代码、WKT 或 `.prj` 路径 |
| `-ocs` | 输出坐标系，默认按数据自动选择 WGS 84 / UTM 带 |
| `-seq` | 排序字段，默认保持输入顺序 |
| `-lng` / `-lat` | 经度 / 纬度字段，默认自动识别（LNG、LAT > 经度、纬度 > X、Y） |
| `-o` | 同名输出已存在时是否覆盖：`y` 覆盖，`n` 默认不覆盖（在名称后加 `_1`、`_2`……） |

- 只有短参数。`?` 是唯一的帮助参数：`rhumb ?` 查看完整帮助，`rhumb ? -seq -o` 只查看指定参数的详细说明。
- 双击或在终端中运行都进入交互模式，命令行参数视为输入的第一行。按回车开始转换，结束后按回车返回；输入 `?` 查看帮助，输入 `q` 退出。
- 带参数且标准输入不是终端时（管道、计划任务等）直接执行并返回退出码；批处理脚本中在命令末尾加 `< NUL`。

示例：

```
rhumb -i points.csv -d ./output -n Points
rhumb -i points.xlsx -d ./output -n Survey -ocs EPSG:32630
rhumb -i points.csv -d ./output -n Points -ics CGCS2000 -ocs 4547
rhumb -i points.csv -d ./data.gdb -n ControlPoints -lng Longitude -lat Latitude
```

## 构建

本项目通过 vcpkg 动态链接 GDAL 等 C 库，所以要先下载并编译这些 C 库，再用 cargo 构建。

### 1. 编译 C 库

打开 **Developer PowerShell for VS 2022**，进入项目根目录，依次输入：

```powershell
vcpkg x-update-baseline --add-initial-baseline
vcpkg install --triplet x64-windows
```

等待编译完成（时间较长）。完成后项目根目录下会生成 `vcpkg_installed/x64-windows/`。

### 2. 构建、调试、测试

在任意终端或 IDE 中直接使用 cargo：

| 作用 | 命令 |
| --- | --- |
| 调试构建 | `cargo build` |
| 运行 | `cargo run -- ?` |
| 测试 | `cargo test --no-fail-fast` |
| 发行构建 | `cargo build --release` |

VS Code 中也可以运行 `dev`、`release`、`test` 任务，或按 F5 调试。

环境变量由 `.cargo/config.toml` 按目标平台设置；`build.rs` 会把 DLL 和 PROJ 数据复制到程序旁边。

Linux / macOS 请安装动态库版本：`vcpkg install --triplet x64-linux-dynamic`（或 `arm64-osx-dynamic`），系统中还需要有 `pkg-config`。

### 3. 发布

发布时需要 `target/release/` 中的以下内容（DLL 仅 Windows）：

```
rhumb.exe
*.dll
share/
└── proj9/
```

程序优先使用同级目录的 `share/proj9/proj.db`，找不到时改用环境变量 `PROJ_DATA` / `PROJ_LIB`。

## 授权许可

本项目采用 [MIT 许可证](https://opensource.org/license/mit)。

本项目依赖GDAL、PROJ等库，自行构建发布时，请同时保留这些库各自的版权和许可声明。

```
MIT License

Copyright (c) <year> <author>

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
