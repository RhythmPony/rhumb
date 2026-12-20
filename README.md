# Rhumb

把 CSV / Excel 中的经纬度（或投影坐标）转换为 Shapefile 或 File GDB 点要素。

## 用法

```
rhumb -i input_path -d output_directory -n output_name [-ics <input_coordinate_system>] [-ocs <output_coordinate_system>] [-seq <sequence_field>] [-lng <longitude_field>] [-lat <latitude_field>] [-o <y|n>]
```

- 只有短参数；`?` 是唯一的帮助参数（`rhumb ?` 看完整帮助，`rhumb ? -seq -o` 只看指定参数）。
- `-ics` 输入坐标系，默认 WGS84；`-ocs` 输出坐标系，默认按数据自动选 WGS 84 / UTM。
- 不带任何参数运行（如双击 exe）进入交互模式：显示用法后保持等待输入，可一行一行补充参数，后输入的覆盖先前的，直接回车开始转换，`q` 退出。

## 工程结构

一个 crate，编译出一个库（`src/lib.rs`，转换逻辑入口 `rhumb::pipeline::run`）和一个可执行文件（`src/main.rs` + `src/interactive.rs`）。

## 构建

```powershell
vcpkg install --triplet x64-windows-static
cargo build --release
```
