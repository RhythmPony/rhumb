use thiserror::Error; // 引入 thiserror 提供的 Error 派生宏：自动实现 std::error::Error 和 Display

// 全项目统一的 Result 别名：错误类型固定为 RhumbError，函数签名里只需写成功类型 Result<T>
pub type Result<T> = std::result::Result<T, RhumbError>;

#[derive(Debug, Error)] // Debug：可用 {:?} 打印；Error：根据下面的 #[error(..)] 生成 Display 文本
pub enum RhumbError {
    #[error("命令行参数错误：{0}")] // {0} 会被替换为元组变体的第 0 个字段（下同）
    Arguments(String), // 命令行参数有误（缺参数、未知参数、名称非法）
    #[error("输入数据错误：{0}")]
    Input(String), // 输入文件找不到、格式不支持、Excel 打不开等
    #[error("字段错误：{0}")]
    Field(String), // 找不到经度/纬度/排序字段
    #[error("坐标解析错误：{0}")]
    Coordinate(String), // 单元格文本无法解析成坐标数值
    #[error("坐标质量检查失败：{0}")]
    Validation(String), // 数值能解析，但超出经纬度合法范围
    #[error("坐标系错误：{0}")]
    Crs(String), // 目标坐标系无法识别或无法自动选择
    #[error("坐标转换错误：{0}")]
    Transform(String), // PROJ/GDAL 坐标转换失败
    #[error("输出错误：{0}")]
    Output(String), // 输出文件/图层创建失败，或同名已存在
    #[error("数据错误：{0}")]
    Data(String), // 其他数据问题（例如没有任何有效坐标）
    #[error(transparent)] // transparent：Display 与 source 直接转发给内部错误，不再额外包装文字
    Io(#[from] std::io::Error), // #[from] 自动生成 From<io::Error>，使 `?` 可以直接转换
    #[error(transparent)]
    Csv(#[from] csv::Error), // CSV 读写错误，同上
    #[error(transparent)]
    Gdal(#[from] gdal::errors::GdalError), // GDAL 调用错误，同上
}
