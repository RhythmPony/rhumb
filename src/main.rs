// rhumb 命令行程序：只负责解析参数、显示结果；转换逻辑在库部分（pipeline.rs 等）
mod interactive;

use rhumb::{
    cli::{parse_args, print_help, print_option_help, Command},
    error::Result,
    pipeline::{self, Args, RunOutcome},
};
use std::process;

// 在屏幕上打印处理结果摘要
fn print_summary(out: &RunOutcome) {
    let report = &out.report;
    if let Some(name) = &out.renamed_to {
        println!("已存在同名输出，本次改用名称：{name}");
    }
    println!("\nRhumb 处理完成");
    println!("输入记录：{}", report.input_records);
    println!("成功记录：{}", report.success_records);
    println!("失败记录：{}", report.failed_records);
    println!("输入坐标系：{}", report.input_crs);
    println!("输出坐标系：{}", report.output_crs);
    println!("输出文件：{}", report.output_path);
    println!("处理报告：{}", out.report_path.display());
    if let Some(p) = &report.error_report {
        println!("错误记录：{}", p);
    }
}

// 执行一次转换并打印摘要（命令行模式与交互模式共用）
pub fn execute(args: &Args) -> Result<()> {
    let out = pipeline::run(args)?;
    print_summary(&out);
    Ok(())
}

// 主流程：成功返回 Ok(())，失败返回错误，由 main 统一打印
fn run() -> Result<()> {
    // env::args() 的第 0 项是程序自身路径，skip(1) 把它跳过，只保留用户参数
    match parse_args(std::env::args().skip(1).collect())? {
        Command::Run(args) => execute(&args),
        Command::Help(tokens) => {
            // 没有跟参数名 → 完整帮助；跟了参数名 → 只显示这些参数的详细说明
            if tokens.is_empty() {
                print_help();
                Ok(())
            } else {
                print_option_help(&tokens)
            }
        }
        Command::Interactive => {
            interactive::run();
            Ok(())
        }
    }
}

// 程序入口：调用 run()，出错时打印错误并以退出码 2 结束
fn main() {
    if let Err(e) = run() {
        eprintln!("\n[ERROR] {e}"); // 错误信息输出到标准错误
        process::exit(2); // 非零退出码，便于脚本判断失败
    }
}
