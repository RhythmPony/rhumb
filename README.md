# Rhumb

把 CSV / Excel 中的经纬度（或投影坐标）转换为 Shapefile 或 File GDB 点要素的命令行工具。

## 用法

```
rhumb -i input_path -d output_directory -n output_name [-ics <input_coordinate_system>] [-ocs <output_coordinate_system>] [-seq <sequence_field>] [-lng <longitude_field>] [-lat <latitude_field>] [-o <y|n>]
```

| 参数 | 说明 |
| --- | --- |
| `-i` | 输入文件（CSV / XLS / XLSX），必需 |
| `-d` | 输出文件夹，或以 `.gdb` 结尾的文件地理数据库路径，必需 |
| `-n` | 输出文件名 / 图层名，必需 |
| `-ics` | 输入坐标系，默认 WGS84；可写 `WGS84`、`CGCS2000`、EPSG 代码、WKT 或 `.prj` 路径 |
| `-ocs` | 输出坐标系，默认按数据自动选择 WGS 84 / UTM 带 |
| `-seq` | 排序字段，默认保持输入顺序 |
| `-lng` / `-lat` | 经度 / 纬度字段，默认自动识别（LNG > 经度 > X，LAT > 纬度 > Y） |
| `-o` | 同名输出已存在时是否覆盖：`y` 覆盖，`n` 不覆盖（默认，在名称后加 `_1`、`_2`……） |

- 只有短参数。`?` 是唯一的帮助参数：`rhumb ?` 查看完整帮助，`rhumb ? -seq -o` 只查看指定参数的详细说明。
- 不带任何参数运行（如双击 `rhumb.exe`）进入交互模式：窗口里始终只有一块参数界面（用法、当前参数与默认值、提示信息），可以一行一行地补充参数，每次输入后这块界面原地刷新；重复输入同一参数会覆盖先前的值；直接按回车开始转换（结果看完后按回车返回参数界面），输入 `?` 查看帮助，输入 `q` 退出。

示例：

```
rhumb -i points.csv -d ./output -n Points
rhumb -i points.xlsx -d ./output -n Survey -ocs EPSG:32630
rhumb -i points.csv -d ./output -n Points -ics CGCS2000 -ocs 4547
rhumb -i points.csv -d ./data.gdb -n ControlPoints -lng Longitude -lat Latitude
```

## 构建

本项目通过 vcpkg 静态链接 GDAL 等 C 库，所以要先下载并编译这些 C 库，再用 cargo 构建。

### 1. 编译 C 库

打开 **Developer PowerShell for VS 2022**，进入项目根目录，依次输入：

```powershell
vcpkg x-update-baseline --add-initial-baseline
vcpkg install --triplet x64-windows-static
```

等待编译完成（时间较长）。完成后项目根目录下会生成 `vcpkg_installed/x64-windows-static/`。

### 2. 在 VS Code 中构建、调试、测试

用 VS Code 打开项目，按 `Ctrl+Shift+P` 运行 `Tasks: Run Task`（或按 `Ctrl+Shift+B`），选择：

| 任务 | 作用 | 命令 |
| --- | --- | --- |
| `dev` | 调试构建 | `cargo build` |
| `test` | 运行测试 | `cargo test --no-fail-fast` |
| `release` | 发行构建 | `cargo build --release` |

这些任务已经在 `.vscode/tasks.json` 里配置好 vcpkg / GDAL 所需的环境变量，所以请通过 VS Code 任务运行，不要在普通终端里直接敲 cargo。调试用 `.vscode/launch.json` 里的 `Rhumb - Debug`，默认参数是 `?`（只显示帮助），可按需改成具体参数；`args` 留空则进入交互模式。

发行构建的程序位于 `target/release/rhumb.exe`。

### 3. 放置 proj.db

坐标转换需要 PROJ 数据库。把

```
vcpkg_installed/x64-windows-static/share/proj/proj.db
```

复制到 `rhumb.exe` 旁边的 `share` 目录下，使发布目录成为：

```
rhumb.exe
share/
└── proj9/
    └── proj.db
```

> 注意：程序在 `rhumb.exe` 同级目录的 `share/proj9/proj.db` 查找该文件，所以子目录名需要是 `proj9`，而不是 vcpkg 里的 `proj`。找不到时程序会改用环境变量 `PROJ_DATA` / `PROJ_LIB` 指向的目录，两者都没有则报错。

## 授权许可

本项目采用 [MIT 许可证](https://opensource.org/license/mit)。

本项目依赖的主要库（GDAL、PROJ、calamine、csv、encoding_rs、regex、serde、thiserror 等）均为 MIT、Apache-2.0、BSD 等宽松许可，MIT 是与它们兼容、限制最少的选择。发布 `rhumb.exe` 时，由于静态链接了 vcpkg 编译的 C 库，请同时保留这些库各自的版权和许可声明。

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
