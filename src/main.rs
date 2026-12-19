use rhumb::{
    cli::{parse_args, print_help},
    error::Result,
};
use std::{io, process}; // io：读取标准输入（按回车退出）；process：以指定退出码结束程序 // 引入本库的参数解析、帮助打印与 Result 别名
                        // 【可优化】下面大量写了 rhumb::xxx::yyy 的完整路径，可在顶部统一 use 引入，让 run() 更易读

// 主流程：成功返回 Ok(())，失败返回错误，由 main 统一打印
fn run() -> Result<()> {
    // 设置proj.db查找路径环境变量 ..\proj9\share\proj.db
    // 注：PROJ 需要 proj.db 才能做坐标转换。这里在“exe 所在目录/proj9/share”里找，找到就告诉 GDAL/PROJ
    let proj_dir = std::env::current_exe()? // 当前 exe 的完整路径
        .parent() // 上一级 = exe 所在目录
        .unwrap() // exe 一定有父目录，这里 unwrap 实际安全
        .join("proj9") // 拼接 proj9
        .join("share"); // 再拼接 share
    if proj_dir.join("proj.db").is_file() {
        let dir = proj_dir.to_string_lossy(); // 路径转字符串
        gdal::config::set_config_option("PROJ_DATA", &dir)?; // PROJ 9+ 读取的环境变量名
        gdal::config::set_config_option("PROJ_LIB", &dir)?; // 旧版本使用的变量名，一并设置以兼容
    } // !!!如果没找到proj.db，需要报错并返回
      // 读取参数，去除第一个
      // 注：env::args() 的第 0 项是程序自身路径，skip(1) 把它跳过，只保留用户参数
    let args = match parse_args(std::env::args().skip(1).collect())? {
        Some(v) => v, // 解析成功，拿到 Args
        None => {
            // 需要显示帮助
            print_help();
            // 没带任何参数（通常是双击 exe）时，窗口会一闪而过，所以等用户按回车再退出
            if std::env::args().len() <= 1 {
                // !!!这个判断没必要吧
                // 【BUG】这里 "\\n" 在普通字符串中是“反斜杠 + n”，会原样打印出 \n 两个字符，应改为 "\n"
                println!("\n按回车键退出...");
                let mut line = String::new();
                let _ = io::stdin().read_line(&mut line); // 阻塞等待回车；忽略读取错误
            }
            return Ok(()); // 显示完帮助就正常结束
        }
    };

    // 读取输入表
    let table = rhumb::input::InputTable::read(&args.input)?;
    // 如果没有表头，报错
    if table.headers.is_empty() {
        return Err(rhumb::error::RhumbError::Input("输入表没有字段标题".into()));
    }
    // 从参数中读取经纬度数据列标题 !!!应该有默认值的
    // 解答：有默认值。未传 -lng/-lat 时，resolve_coordinate_fields 内部会按 LNG > 经度 > X、LAT > 纬度 > Y 自动识别
    let (lng_idx, lat_idx) = rhumb::fields::resolve_coordinate_fields(
        &table.headers,
        args.lng.as_deref(),
        args.lat.as_deref(),
    )?;
    // 从参数中读取排序列标题，然后转置？
    // 解答：这里的 transpose 不是矩阵转置，而是把 Option<Result<usize>> 翻转成 Result<Option<usize>>，
    //   这样才能用 ? 传播错误：没给 -seq → Ok(None)；给了且找到 → Ok(Some(下标))；给了但找不到 → Err
    let sort_idx = args
        .seq
        .as_deref()
        .map(|s| rhumb::fields::resolve_field(&table.headers, s))
        .transpose()?;

    // 这行没看懂
    // 解答：给每一行配上“源表行号”，形成 (行号, 该行数据) 的列表。
    //   enumerate() 提供从 0 开始的序号 i；+2 是因为：序号从 0 算起要 +1 变成 1 开始，表头又占了第 1 行，所以再 +1。
    //   即序号 0 的第一条数据对应源表第 2 行。这样即使后面排序打乱顺序，错误报告仍能指回原表里的真实行号。
    //   注意：into_iter() 把 table.rows 的所有权移走了，所以后面只能用 table.rows_len 取总行数。
    let mut indexed: Vec<(usize, Vec<String>)> = table
        .rows
        .into_iter()
        .enumerate()
        .map(|(i, r)| (i + 2, r))
        .collect();
    // 指定了排序字段就做稳定排序
    if let Some(idx) = sort_idx {
        rhumb::sort::stable_sort(&mut indexed, idx);
    }

    let mut valid = Vec::new(); // 解析并校验通过的点
    let mut errors: Vec<rhumb::report::ErrorRecord> = Vec::new(); // 失败行的错误记录
    for (source_row, row) in indexed {
        // 整行都是空白 → 视为空行，既不算成功也不算失败
        // 【注意】这类空行仍计入 input_records，所以 输入 ≠ 成功 + 失败
        if row.iter().all(|v| v.trim().is_empty()) {
            continue;
        }
        // 取经度、纬度单元格文本；行太短（缺列）时按空串处理
        let lng_text = row.get(lng_idx).map(String::as_str).unwrap_or("");
        let lat_text = row.get(lat_idx).map(String::as_str).unwrap_or("");
        // 经度、纬度各自解析，得到一对 Result，用元组一起匹配
        let parsed = (
            rhumb::coordinate::parse_coordinate(lng_text, rhumb::coordinate::Axis::Longitude),
            rhumb::coordinate::parse_coordinate(lat_text, rhumb::coordinate::Axis::Latitude),
        );
        match parsed {
            // 两个都解析成功 → 再做范围校验
            (Ok(lng), Ok(lat)) => {
                if let Err(e) = rhumb::validation::validate(lng, lat) {
                    // 超出合法范围 → 记入错误
                    errors.push(rhumb::report::ErrorRecord::new(
                        source_row,
                        lng_text,
                        lat_text,
                        &e.to_string(),
                    ));
                } else {
                    // 通过 → 保存为有效点（x、y 先占位为 0，稍后统一转换）；row 的所有权移入 attributes
                    valid.push(rhumb::output::PointRecord {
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
            (Err(e1), Err(e2)) => errors.push(rhumb::report::ErrorRecord::new(
                source_row,
                lng_text,
                lat_text,
                &format!("经度：{e1}；纬度：{e2}"),
            )),
            // 只有经度失败
            (Err(e), _) => errors.push(rhumb::report::ErrorRecord::new(
                source_row,
                lng_text,
                lat_text,
                &e.to_string(),
            )),
            // 只有纬度失败
            (_, Err(e)) => errors.push(rhumb::report::ErrorRecord::new(
                source_row,
                lng_text,
                lat_text,
                &e.to_string(),
            )),
        }
    }
    // 一个有效点也没有：仍写出错误 CSV 和处理报告，方便用户排查，然后以错误结束
    if valid.is_empty() {
        let mut report = rhumb::report::ProcessingReport::new(
            &args.input,
            &args.output_dir,
            &args.name,
            "未生成（无有效坐标）",
            table.rows_len,
            0,
            errors.len(),
        );
        let error_path = rhumb::report::write_error_csv(&args.output_dir, &args.name, &errors)?; // 写错误 CSV
        report.error_report = error_path.map(|p| p.to_string_lossy().to_string()); // 记录其路径（Path → String）
        let report_path = rhumb::report::write_report(&args.output_dir, &args.name, &report)?; // 写 JSON 报告
        println!(
            "没有有效坐标可生成矢量。错误记录：{}",
            report.error_report.as_deref().unwrap_or("无")
        );
        println!("处理报告：{}", report_path.display());
        return Err(rhumb::error::RhumbError::Data(
            "没有可输出的有效坐标记录".into(),
        ));
    }
    // 确定目标坐标系：用户指定，或按有效点范围自动选 UTM
    let target_srs = rhumb::crs::resolve_target(args.coordinate_system.as_deref(), &valid)?;
    let target_label = rhumb::crs::describe(&target_srs); // 供报告和屏幕显示的坐标系名称
                                                          // 把全部有效点从 WGS 84 经纬度转换到目标坐标系（写入每个点的 x、y）
    rhumb::transform::transform_all(&mut valid, &target_srs)?;
    // 创建处理报告（输出路径、错误报告路径稍后补上）
    let mut report = rhumb::report::ProcessingReport::new(
        &args.input,
        &args.output_dir,
        &args.name,
        &target_label,
        table.rows_len,
        valid.len(),
        errors.len(),
    );
    // 写出 Shapefile 或 GDB 图层
    let output_path = rhumb::output::write_output(
        &args.output_dir,
        &args.name,
        &table.headers,
        &valid,
        &target_srs,
    )?;
    report.output_path = output_path.to_string_lossy().to_string(); // 记录输出路径
                                                                    // 写错误 CSV（没有错误则返回 None）并记录其路径
    let error_path = rhumb::report::write_error_csv(&args.output_dir, &args.name, &errors)?;
    report.error_report = error_path.map(|p| p.to_string_lossy().to_string());
    // 写 JSON 处理报告
    let report_path = rhumb::report::write_report(&args.output_dir, &args.name, &report)?;
    // 在屏幕上打印处理结果摘要
    println!("\nrhumb 处理完成");
    println!("输入记录：{}", report.input_records);
    println!("成功记录：{}", report.success_records);
    println!("失败记录：{}", report.failed_records);
    println!("输出坐标系：{}", report.output_crs);
    println!("输出文件：{}", report.output_path);
    println!("处理报告：{}", report_path.display());
    if let Some(p) = report.error_report {
        println!("错误记录：{}", p);
    }
    Ok(())
    // 【可优化】run() 近 80 行，职责偏多；可拆成 load_points()（读取+解析+校验）、convert()、write_all() 几个小函数
    // !!!帮我优化按功能拆分
}

// 程序入口：调用 run()，出错时打印错误并以退出码 2 结束
fn main() {
    match run() {
        Ok(()) => {} // 成功：什么也不做，正常退出（退出码 0）
        Err(e) => {
            eprintln!("\n[ERROR] {}", e); // 错误信息输出到标准错误
                                          // 无参数（双击启动）时暂停，让用户有机会看到错误信息
            if std::env::args().len() <= 1 {
                eprintln!("按回车键退出...");
                let mut line = String::new();
                let _ = io::stdin().read_line(&mut line);
            }
            process::exit(2); // 非零退出码，便于脚本判断失败
        }
    }
}
