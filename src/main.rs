use rhumb::{
    cli::{parse_args, print_help, print_option_help, Args, Command}, // 参数解析、帮助打印、参数结构体与命令枚举
    coordinate::{parse_coordinate, Axis},                            // 坐标文本解析与坐标轴类型
    crs,                                                             // 目标坐标系解析
    error::{Result, RhumbError},                                     // 统一错误类型与 Result 别名
    fields,                                                          // 表头字段匹配
    input::InputTable,                                               // 输入表读取
    output::{self, PointRecord},                                     // 输出写入、点记录
    report::{self, ErrorRecord, ProcessingReport},                   // 报告与错误记录
    sort,                                                            // 排序
    transform,                                                       // 坐标转换
    validation,                                                      // 范围校验
};
use std::{io, process}; // io：读取标准输入（按回车退出）；process：以指定退出码结束程序

// 是否没带任何命令行参数（通常是双击 exe 启动）
// 帮助页和错误信息在“双击启动”时窗口会一闪而过，所以只有这种情况才需要等用户按回车；
// 在命令行里敲 `Rhumb -h` 这类有参数的调用则不该停下来等输入（否则脚本里会被卡住）
fn launched_without_args() -> bool {
    std::env::args().len() <= 1
}

// 阻塞等待用户按回车；忽略读取错误
fn wait_for_enter() {
    let mut line = String::new();
    let _ = io::stdin().read_line(&mut line);
}

// 设置并检查 proj.db（PROJ 做坐标转换必需的数据库）：
//   1. 优先使用 exe 所在目录下的 proj9/share/proj.db（发布包自带），找到就告诉 GDAL/PROJ；
//   2. 没有的话，接受环境变量 PROJ_DATA / PROJ_LIB 指向的目录（开发、测试环境通常这样配置）；
//   3. 都找不到就报错返回，避免后面转换时才出现难懂的 GDAL 错误
fn configure_proj() -> Result<()> {
    let exe_dir = std::env::current_exe()?
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default(); // exe 所在目录
    let bundled = exe_dir.join("proj9").join("share"); // 发布包自带的 PROJ 数据目录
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
    lng_idx: usize,           // 经度列下标
    lat_idx: usize,           // 纬度列下标
    valid: Vec<PointRecord>,  // 解析并校验通过的点
    errors: Vec<ErrorRecord>, // 失败行的错误记录
}

// 逐行解析经纬度并校验；indexed 是 (源行号, 整行数据) 列表（已按需排序）
fn parse_rows(
    indexed: Vec<(usize, Vec<String>)>,
    lng_idx: usize,
    lat_idx: usize,
) -> (Vec<PointRecord>, Vec<ErrorRecord>) {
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
        let parsed = (
            parse_coordinate(lng_text, Axis::Longitude),
            parse_coordinate(lat_text, Axis::Latitude),
        );
        match parsed {
            // 两个都解析成功 → 再做范围校验
            (Ok(lng), Ok(lat)) => {
                if let Err(e) = validation::validate(lng, lat) {
                    // 超出合法范围 → 记入错误
                    errors.push(ErrorRecord::new(
                        source_row,
                        lng_text,
                        lat_text,
                        &e.to_string(),
                    ));
                } else {
                    // 通过 → 保存为有效点（x、y 先占位为 0，稍后统一转换）；row 的所有权移入 attributes
                    valid.push(PointRecord {
                        source_row,
                        attributes: row,
                        longitude: lng,
                        latitude: lat,
                        x: 0.0,
                        y: 0.0,
                    });
                }
            }
            // 两个都失败 → 错误信息合并写出
            (Err(e1), Err(e2)) => errors.push(ErrorRecord::new(
                source_row,
                lng_text,
                lat_text,
                &format!("经度：{e1}；纬度：{e2}"),
            )),
            // 只有经度失败
            (Err(e), _) => errors.push(ErrorRecord::new(
                source_row,
                lng_text,
                lat_text,
                &e.to_string(),
            )),
            // 只有纬度失败
            (_, Err(e)) => errors.push(ErrorRecord::new(
                source_row,
                lng_text,
                lat_text,
                &e.to_string(),
            )),
        }
    }
    (valid, errors)
}

// 第一阶段：读取输入表 → 确定字段 → 排序 → 逐行解析校验
fn load_points(args: &Args) -> Result<Loaded> {
    // 读取输入表
    let table = InputTable::read(&args.input)?;
    // 如果没有表头，报错
    if table.headers.is_empty() {
        return Err(RhumbError::Input("输入表没有字段标题".into()));
    }
    // 确定经纬度列：未传 -lng/-lat 时按 LNG > 经度 > X、LAT > 纬度 > Y 自动识别
    let (lng_idx, lat_idx) = fields::resolve_coordinate_fields(
        &table.headers,
        args.lng.as_deref(),
        args.lat.as_deref(),
    )?;
    // 确定排序列：Option<Result<usize>> 经 transpose 变成 Result<Option<usize>>，才能用 ? 传播错误
    let sort_idx = args
        .seq
        .as_deref()
        .map(|s| fields::resolve_field(&table.headers, s))
        .transpose()?;
    // 给每一行配上它在源文件中的真实行号，形成 (行号, 该行数据) 列表；
    // 这样即使后面排序打乱了顺序，错误报告仍能指回源文件里的真实行号
    let mut indexed: Vec<(usize, Vec<String>)> =
        table.row_numbers.into_iter().zip(table.rows).collect();
    // 指定了排序字段就做稳定排序
    if let Some(idx) = sort_idx {
        sort::stable_sort(&mut indexed, idx);
    }
    let (valid, errors) = parse_rows(indexed, lng_idx, lat_idx);
    Ok(Loaded {
        headers: table.headers,
        input_records: table.rows_len,
        lng_idx,
        lat_idx,
        valid,
        errors,
    })
}

// 第二阶段：确定目标坐标系并转换；个别点转换失败时记入 errors，其余继续
// 返回 (转换成功的点, 目标坐标系)
fn convert_points(
    loaded: &mut Loaded,
    args: &Args,
) -> Result<(Vec<PointRecord>, gdal::spatial_ref::SpatialRef)> {
    // 确定目标坐标系：用户指定，或按有效点范围自动选 UTM
    let target_srs = crs::resolve_target(args.coordinate_system.as_deref(), &loaded.valid)?;
    // 把全部有效点从 WGS 84 经纬度转换到目标坐标系（valid 的所有权交给 transform_all）
    let outcome = transform::transform_all(std::mem::take(&mut loaded.valid), &target_srs)?;
    for (p, msg) in &outcome.failed {
        // 原始经纬度文本取自该行的单元格（行太短则为空串）
        let lng_text = p
            .attributes
            .get(loaded.lng_idx)
            .map(String::as_str)
            .unwrap_or("");
        let lat_text = p
            .attributes
            .get(loaded.lat_idx)
            .map(String::as_str)
            .unwrap_or("");
        loaded
            .errors
            .push(ErrorRecord::new(p.source_row, lng_text, lat_text, msg));
    }
    Ok((outcome.ok, target_srs))
}

// 没有任何有效点可输出时：仍写出错误 CSV 和处理报告，方便用户排查，然后以错误结束
fn finish_without_output(
    args: &Args,
    name: &str,
    mut report: ProcessingReport,
    errors: &[ErrorRecord],
) -> Result<()> {
    report.output_crs = "未生成（无有效坐标）".into();
    let error_path = report::write_error_csv(&args.output_dir, name, errors)?; // 写错误 CSV
    report.error_report = error_path.map(|p| p.to_string_lossy().to_string()); // 记录其路径（Path → String）
    let report_path = report::write_report(&args.output_dir, name, &report)?; // 写 JSON 报告
    println!(
        "没有有效坐标可生成矢量。错误记录：{}",
        report.error_report.as_deref().unwrap_or("无")
    );
    println!("处理报告：{}", report_path.display());
    Err(RhumbError::Data("没有可输出的有效坐标记录".into()))
}

// 在屏幕上打印处理结果摘要
fn print_summary(report: &ProcessingReport, report_path: &std::path::Path) {
    println!("\nRhumb 处理完成");
    println!("输入记录：{}", report.input_records);
    println!("成功记录：{}", report.success_records);
    println!("失败记录：{}", report.failed_records);
    println!("输出坐标系：{}", report.output_crs);
    println!("输出文件：{}", report.output_path);
    println!("处理报告：{}", report_path.display());
    if let Some(p) = &report.error_report {
        println!("错误记录：{}", p);
    }
}

// 主流程：成功返回 Ok(())，失败返回错误，由 main 统一打印
fn run() -> Result<()> {
    // 读取参数，去除第一个（env::args() 的第 0 项是程序自身路径，skip(1) 把它跳过，只保留用户参数）
    let args = match parse_args(std::env::args().skip(1).collect())? {
        Command::Run(a) => a, // 正常执行
        Command::Help(tokens) => {
            // 显示帮助：没有跟参数名 → 完整帮助；跟了参数名 → 只显示这些参数的详细说明
            if tokens.is_empty() {
                print_help();
            } else {
                print_option_help(&tokens)?;
            }
            // 双击启动时窗口会一闪而过，等用户按回车再退出
            if launched_without_args() {
                println!("\n按回车键退出...");
                wait_for_enter();
            }
            return Ok(()); // 显示完帮助就正常结束
        }
    };
    configure_proj()?; // 只有真正要处理数据时才检查 proj.db（显示帮助不需要它）

    // 确定最终输出名称：-o n（默认）时若同名已存在，会自动改成 name_1、name_2 ……
    let name = output::resolve_name(&args.output_dir, &args.name, args.overwrite)?;
    if name != args.name {
        println!("已存在同名输出，本次改用名称：{name}");
    }

    // 第一阶段：读取、排序、解析
    let mut loaded = load_points(&args)?;
    // 创建处理报告，先填入基本信息
    let mut report = ProcessingReport::new(&args.input, &args.output_dir, &name);
    report.input_records = loaded.input_records;
    // 一个有效点也没有：写报告后结束
    if loaded.valid.is_empty() {
        report.failed_records = loaded.errors.len();
        return finish_without_output(&args, &name, report, &loaded.errors);
    }
    // 第二阶段：坐标转换
    let (valid, target_srs) = convert_points(&mut loaded, &args)?;
    report.failed_records = loaded.errors.len();
    // 转换后一个点也没剩：同样写报告后结束
    if valid.is_empty() {
        return finish_without_output(&args, &name, report, &loaded.errors);
    }
    report.success_records = valid.len();
    report.output_crs = crs::describe(&target_srs); // 供报告和屏幕显示的坐标系名称

    // 第三阶段：写出 Shapefile 或 GDB 图层，再写错误记录与处理报告
    let output_path = output::write_output(
        &args.output_dir,
        &name,
        &loaded.headers,
        &valid,
        &target_srs,
        args.overwrite,
    )?;
    report.output_path = output_path.to_string_lossy().to_string(); // 记录输出路径
                                                                    // 写错误 CSV（没有错误则返回 None）并记录其路径
    let error_path = report::write_error_csv(&args.output_dir, &name, &loaded.errors)?;
    if error_path.is_none() && args.overwrite {
        report::remove_stale_error_csv(&args.output_dir, &name)?; // 覆盖模式：清掉上次运行遗留的错误记录
    }
    report.error_report = error_path.map(|p| p.to_string_lossy().to_string());
    // 写 JSON 处理报告
    let report_path = report::write_report(&args.output_dir, &name, &report)?;
    print_summary(&report, &report_path);
    Ok(())
}

// 程序入口：调用 run()，出错时打印错误并以退出码 2 结束
fn main() {
    match run() {
        Ok(()) => {} // 成功：什么也不做，正常退出（退出码 0）
        Err(e) => {
            eprintln!("\n[ERROR] {}", e); // 错误信息输出到标准错误
                                          // 无参数（双击启动）时暂停，让用户有机会看到错误信息
            if launched_without_args() {
                eprintln!("按回车键退出...");
                wait_for_enter();
            }
            process::exit(2); // 非零退出码，便于脚本判断失败
        }
    }
}
