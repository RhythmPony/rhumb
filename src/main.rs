// rhumb 命令行程序：只负责解析参数、显示结果；转换逻辑在库部分（pipeline.rs 等）
mod interactive;

use rhumb::{
    cli::{parse_args, print_help, print_option_help, Command},
    error::Result,
    pipeline::{self, Args, RunOutcome},
};
use std::{io::IsTerminal, process};

// 把处理结果摘要整理成文本（命令行模式直接打印，交互模式显示在参数界面里）
fn summary_text(out: &RunOutcome) -> String {
    let report = &out.report;
    let mut s = String::new();
    if let Some(name) = &out.renamed_to {
        s.push_str(&format!("已存在同名输出，本次改用名称：{name}\n"));
    }
    s.push_str("Rhumb 处理完成\n");
    s.push_str(&format!("输入记录：{}\n", report.input_records));
    s.push_str(&format!("成功记录：{}\n", report.success_records));
    s.push_str(&format!("失败记录：{}\n", report.failed_records));
    s.push_str(&format!("输入坐标系：{}\n", report.input_crs));
    s.push_str(&format!("输出坐标系：{}\n", report.output_crs));
    s.push_str(&format!("输出文件：{}\n", report.output_path));
    s.push_str(&format!("处理报告：{}\n", out.report_path.display()));
    if let Some(p) = &report.error_report {
        s.push_str(&format!("错误记录：{p}\n"));
    }
    s
}

// 执行一次转换，返回结果摘要文本（交互模式用）
pub fn convert_text(args: &Args) -> Result<String> {
    Ok(summary_text(&pipeline::run(args)?))
}

// 执行一次转换并打印摘要（命令行模式用）
pub fn execute(args: &Args) -> Result<()> {
    println!("\n{}", convert_text(args)?.trim_end());
    Ok(())
}

// 主流程：成功返回 Ok(())，失败返回错误，由 main 统一打印
fn run() -> Result<()> {
    // env::args() 的第 0 项是程序自身路径，skip(1) 把它跳过，只保留用户参数
    let tokens: Vec<String> = std::env::args().skip(1).collect();
    // 在终端里（双击或 cmd 调用）一律进入交互界面，命令行参数等同于输入的第一行；
    // 带参数且标准输入不是终端（脚本、计划任务、管道）时直接执行，以退出码返回结果
    if tokens.is_empty() || std::io::stdin().is_terminal() {
        interactive::run(tokens);
        return Ok(());
    }
    match parse_args(tokens)? {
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
            interactive::run(Vec::new());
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
