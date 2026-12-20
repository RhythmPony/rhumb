// 完整转换流程（库的主入口）：读取输入表 → 确定字段 → 排序 → 解析校验 → 坐标转换 → 写出矢量 → 写报告
// 命令行程序（rhumb-cli）只负责收集参数并调用 run；别的程序也可以直接 `rhumb::pipeline::run(&args)`
use crate::{
    coordinate::{parse_coordinate, Axis},
    crs,
    error::{Result, RhumbError},
    fields,
    input::InputTable,
    output::{self, PointRecord},
    report::{self, ErrorRecord, ProcessingReport},
    sort, transform, validation,
};
use std::path::PathBuf;

// 转换参数：保存用户给定的各个选项
#[derive(Debug, Clone, Default)]
pub struct Args {
    pub input: String,                  // -i：输入文件路径（CSV / XLS / XLSX）
    pub output_dir: String,             // -d：输出目录，或以 .gdb 结尾的文件地理数据库路径
    pub name: String,                   // -n：输出文件名 / 图层名
    pub input_crs: Option<String>,      // -ics：输入坐标系；None = WGS 84（EPSG:4326）
    pub output_crs: Option<String>,     // -ocs：输出坐标系；None = 自动选 UTM
    pub seq: Option<String>,            // -seq：排序字段；None = 保持输入顺序
    pub lng: Option<String>,            // -lng：经度（X）字段名；None = 自动识别
    pub lat: Option<String>,            // -lat：纬度（Y）字段名；None = 自动识别
    pub overwrite: bool,                // -o：同名输出已存在时是否覆盖；false = 不覆盖，在名称后加递增序号
}

// 一次转换成功后的结果
pub struct RunOutcome {
    pub report: ProcessingReport,    // 处理报告（内容与写出的 JSON 一致）
    pub report_path: PathBuf,        // 处理报告文件路径
    pub renamed_to: Option<String>,  // 同名输出已存在且不覆盖时，实际使用的新名称
}

// 设置并检查 proj.db（PROJ 做坐标转换必需的数据库）：
//   1. 优先使用 exe 所在目录下的 share/proj9/proj.db（发布包自带），找到就告诉 GDAL/PROJ；
//   2. 没有的话，接受环境变量 PROJ_DATA / PROJ_LIB 指向的目录（开发、测试环境通常这样配置）；
//   3. 都找不到就报错返回，避免后面转换时才出现难懂的 GDAL 错误
pub fn configure_proj() -> Result<()> {
    let exe_dir = std::env::current_exe()?.parent().map(|p| p.to_path_buf()).unwrap_or_default(); // exe 所在目录
    let bundled = exe_dir.join("share").join("proj9"); // 发布包自带的 PROJ 数据目录
    if bundled.join("proj.db").is_file() {
        let dir = bundled.to_string_lossy(); // 路径转字符串
        gdal::config::set_config_option("PROJ_DATA", &dir)?; // PROJ 9+ 读取的环境变量名
        gdal::config::set_config_option("PROJ_LIB", &dir)?; // 旧版本使用的变量名，一并设置以兼容
        return Ok(());
    }
    // 环境变量可以包含多个以路径分隔符（Windows 为 ;）隔开的目录，逐个检查
    for var in ["PROJ_DATA", "PROJ_LIB"] {
        if let Some(value) = std::env::var_os(var) {
            if std::env::split_paths(&value).any(|d| d.join("proj.db").is_file()) {
                return Ok(());
            }
        }
    }
    Err(RhumbError::Crs(format!(
        "找不到 PROJ 数据库 proj.db：已查找 {}，环境变量 PROJ_DATA / PROJ_LIB 也未指向包含 proj.db 的目录。请检查程序目录下的 proj9\\share 是否完整。",
        bundled.join("proj.db").display()
    )))
}

// 读取并解析输入后得到的全部数据
struct Loaded {
    headers: Vec<String>,     // 表头
    input_records: usize,     // 输入数据行数
    lng_idx: usize,           // 经度（X）列下标
    lat_idx: usize,           // 纬度（Y）列下标
    valid: Vec<PointRecord>,  // 解析并校验通过的点
    errors: Vec<ErrorRecord>, // 失败行的错误记录
}

// 逐行解析坐标并校验；indexed 是 (源行号, 整行数据) 列表（已按需排序）
// geographic = true：输入是经纬度，按 [-180,180] / [-90,90] 校验范围；false：输入是投影坐标（米），只要求是有限数值
fn parse_rows(indexed: Vec<(usize, Vec<String>)>, lng_idx: usize, lat_idx: usize, geographic: bool) -> (Vec<PointRecord>, Vec<ErrorRecord>) {
    let mut valid = Vec::new(); // 解析并校验通过的点
    let mut errors = Vec::new(); // 失败行的错误记录
    for (source_row, row) in indexed {
        // 整行都是空白 → 视为空行，既不算成功也不算失败
        if row.iter().all(|v| v.trim().is_empty()) {
            continue;
        }
        // 取经度、纬度单元格文本；行太短（缺列）时按空串处理
        let lng_text = row.get(lng_idx).map(String::as_str).unwrap_or("");
        let lat_text = row.get(lat_idx).map(String::as_str).unwrap_or("");
        // 经度、纬度各自解析，得到一对 Result，用元组一起匹配
        let parsed = (parse_coordinate(lng_text, Axis::Longitude), parse_coordinate(lat_text, Axis::Latitude));
        match parsed {
            // 两个都解析成功 → 再做范围校验（仅地理坐标系）
            (Ok(lng), Ok(lat)) => {
                let checked = if geographic { validation::validate(lng, lat) } else { Ok(()) };
                if let Err(e) = checked {
                    errors.push(ErrorRecord::new(source_row, lng_text, lat_text, &e.to_string()));
                } else {
                    // 通过 → 保存为有效点（x、y 先占位为 0，稍后统一转换）；row 的所有权移入 attributes
                    valid.push(PointRecord { source_row, attributes: row, longitude: lng, latitude: lat, x: 0.0, y: 0.0 });
                }
            }
            // 两个都失败 → 错误信息合并写出
            (Err(e1), Err(e2)) => errors.push(ErrorRecord::new(source_row, lng_text, lat_text, &format!("经度：{e1}；纬度：{e2}"))),
            // 只有一个失败
            (Err(e), _) | (_, Err(e)) => errors.push(ErrorRecord::new(source_row, lng_text, lat_text, &e.to_string())),
        }
    }
    (valid, errors)
}

// 第一阶段：读取输入表 → 确定字段 → 排序 → 逐行解析校验
fn load_points(args: &Args, geographic: bool) -> Result<Loaded> {
    let table = InputTable::read(&args.input)?; // 读取输入表
    if table.headers.is_empty() {
        return Err(RhumbError::Input("输入表没有字段标题".into()));
    }
    // 确定经纬度列：未传 -lng/-lat 时按 LNG > 经度 > X、LAT > 纬度 > Y 自动识别
    let (lng_idx, lat_idx) = fields::resolve_coordinate_fields(&table.headers, args.lng.as_deref(), args.lat.as_deref())?;
    // 确定排序列：Option<Result<usize>> 经 transpose 变成 Result<Option<usize>>，才能用 ? 传播错误
    let sort_idx = args.seq.as_deref().map(|s| fields::resolve_field(&table.headers, s)).transpose()?;
    // 给每一行配上它在源文件中的真实行号；即使后面排序打乱了顺序，错误报告仍能指回源文件里的真实行号
    let mut indexed: Vec<(usize, Vec<String>)> = table.row_numbers.into_iter().zip(table.rows).collect();
    if let Some(idx) = sort_idx {
        sort::stable_sort(&mut indexed, idx); // 稳定排序
    }
    let (valid, errors) = parse_rows(indexed, lng_idx, lat_idx, geographic);
    Ok(Loaded { headers: table.headers, input_records: table.rows_len, lng_idx, lat_idx, valid, errors })
}

// 第二阶段：确定目标坐标系并转换；个别点转换失败时记入 errors，其余继续
// 返回 (转换成功的点, 目标坐标系)
fn convert_points(
    loaded: &mut Loaded,
    args: &Args,
    input_srs: &gdal::spatial_ref::SpatialRef,
) -> Result<(Vec<PointRecord>, gdal::spatial_ref::SpatialRef)> {
    // 确定目标坐标系：用户指定，或按有效点范围自动选 UTM 带
    let target_srs = crs::resolve_target_from(args.output_crs.as_deref(), &loaded.valid, input_srs)?;
    // 把全部有效点从输入坐标系转换到目标坐标系（valid 的所有权交给 transform_from）
    let outcome = transform::transform_from(std::mem::take(&mut loaded.valid), input_srs, &target_srs)?;
    for (p, msg) in &outcome.failed {
        let lng_text = p.attributes.get(loaded.lng_idx).map(String::as_str).unwrap_or("");
        let lat_text = p.attributes.get(loaded.lat_idx).map(String::as_str).unwrap_or("");
        loaded.errors.push(ErrorRecord::new(p.source_row, lng_text, lat_text, msg));
    }
    Ok((outcome.ok, target_srs))
}

// 没有任何有效点可输出时：仍写出错误 CSV 和处理报告，方便用户排查，然后以错误结束
fn finish_without_output(args: &Args, name: &str, mut report: ProcessingReport, errors: &[ErrorRecord]) -> Result<RunOutcome> {
    report.output_crs = "未生成（无有效坐标）".into();
    let error_path = report::write_error_csv(&args.output_dir, name, errors)?; // 写错误 CSV
    report.error_report = error_path.map(|p| p.to_string_lossy().to_string());
    let report_path = report::write_report(&args.output_dir, name, &report)?; // 写 JSON 报告
    Err(RhumbError::Data(format!(
        "没有可输出的有效坐标记录。错误记录：{}；处理报告：{}",
        report.error_report.as_deref().unwrap_or("无"),
        report_path.display()
    )))
}

// 主流程：成功返回 RunOutcome，失败返回错误（由调用方决定怎么显示）
pub fn run(args: &Args) -> Result<RunOutcome> {
    configure_proj()?; // 只有真正要处理数据时才检查 proj.db

    // 先解析输入坐标系，写错了马上报错，不必等读完文件
    let input_srs = crs::resolve_input(args.input_crs.as_deref())?;
    let geographic = input_srs.is_geographic();

    // 确定最终输出名称：-o n（默认）时若同名已存在，会自动改成 name_1、name_2 ……
    let name = output::resolve_name(&args.output_dir, &args.name, args.overwrite)?;
    let renamed_to = (name != args.name).then(|| name.clone());

    let mut loaded = load_points(args, geographic)?; // 第一阶段：读取、排序、解析
    let mut report = ProcessingReport::new(&args.input, &args.output_dir, &name);
    report.input_records = loaded.input_records;
    report.input_crs = crs::describe(&input_srs);
    // 一个有效点也没有：写报告后结束
    if loaded.valid.is_empty() {
        report.failed_records = loaded.errors.len();
        return finish_without_output(args, &name, report, &loaded.errors);
    }
    // 第二阶段：坐标转换
    let (valid, target_srs) = convert_points(&mut loaded, args, &input_srs)?;
    report.failed_records = loaded.errors.len();
    // 转换后一个点也没剩：同样写报告后结束
    if valid.is_empty() {
        return finish_without_output(args, &name, report, &loaded.errors);
    }
    report.success_records = valid.len();
    report.output_crs = crs::describe(&target_srs);

    // 第三阶段：写出 Shapefile 或 GDB 图层，再写错误记录与处理报告
    let output_path = output::write_output(&args.output_dir, &name, &loaded.headers, &valid, &target_srs, args.overwrite)?;
    report.output_path = output_path.to_string_lossy().to_string();
    let error_path = report::write_error_csv(&args.output_dir, &name, &loaded.errors)?; // 没有错误则返回 None
    if error_path.is_none() && args.overwrite {
        report::remove_stale_error_csv(&args.output_dir, &name)?; // 覆盖模式：清掉上次运行遗留的错误记录
    }
    report.error_report = error_path.map(|p| p.to_string_lossy().to_string());
    let report_path = report::write_report(&args.output_dir, &name, &report)?;
    Ok(RunOutcome { report, report_path, renamed_to })
}
