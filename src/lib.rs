// 库入口（crate root）：声明本库包含的全部子模块；pub 表示对外可见（main.rs 与 tests/ 都通过 rhumb:: 访问它们）
pub mod cli; // 命令行参数解析与帮助文本
pub mod coordinate; // 坐标文本解析（十进制 / 度分秒 / 度分 / 方向字母）
pub mod crs; // 目标坐标系解析，以及 UTM 自动选带
pub mod error; // 统一错误类型 RhumbError 与 Result 别名
pub mod fields; // 表头字段名匹配（经度、纬度、排序字段）
pub mod input; // 读取 CSV / XLS / XLSX，统一成二维字符串表
pub mod output; // 写出 Shapefile / File GDB 点图层
pub mod report; // 处理报告（JSON）与错误记录（CSV）
pub mod sort; // 按指定字段做稳定排序
pub mod transform; // WGS 84 经纬度 → 目标坐标系的坐标转换
pub mod validation; // 经纬度数值范围校验
