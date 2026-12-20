// 交互模式：无参数启动（如双击 exe）时进入。命令行窗口保持打开，用户可以一行一行地补充 / 修改参数
use rhumb::cli::{self, Settings};
use std::io::{self, BufRead, Write};

// 提示信息：用法一行 + “更多帮助请输入?”
fn print_banner() {
    println!("{}", cli::usage_line());
    println!("更多帮助请输入?");
}

// 交互循环：一行输入 → 合并进当前参数并显示；空行 → 开始转换；? → 帮助；q → 退出
pub fn run() {
    print_banner();
    let mut settings = Settings::new();
    let stdin = io::stdin();
    loop {
        print!("\n> ");
        let _ = io::stdout().flush(); // 提示符没有换行，必须手动刷新才会立刻显示
        let mut line = String::new();
        match stdin.lock().read_line(&mut line) {
            Ok(0) | Err(_) => break, // 输入结束（Ctrl+Z / 管道关闭）或读取失败
            Ok(_) => {}
        }
        let line = line.trim();
        // q / quit / exit：退出
        if ["q", "quit", "exit"].iter().any(|w| line.eq_ignore_ascii_case(w)) {
            break;
        }
        // 空行：参数齐全就开始转换，缺什么就说什么
        if line.is_empty() {
            match settings.to_args() {
                Ok(args) => match crate::execute(&args) {
                    Ok(()) => println!("\n可修改参数后按回车再次转换，输入 q 退出。"),
                    Err(e) => eprintln!("\n[ERROR] {e}"),
                },
                Err(e) => eprintln!("[ERROR] {e}"),
            }
            continue;
        }
        let mut tokens = match cli::split_line(line) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("[ERROR] {e}");
                continue;
            }
        };
        // 用户把整条命令粘贴过来（以 rhumb / rhumb.exe 开头）时，忽略程序名
        if tokens.first().map(|t| t.eq_ignore_ascii_case("rhumb") || t.eq_ignore_ascii_case("rhumb.exe")).unwrap_or(false) {
            tokens.remove(0);
        }
        // 帮助：? 显示完整帮助；? 后跟参数名则只显示这些参数的详细说明
        if tokens.first().map(String::as_str) == Some("?") {
            if tokens.len() == 1 {
                cli::print_help();
            } else if let Err(e) = cli::print_option_help(&tokens[1..]) {
                eprintln!("[ERROR] {e}");
            }
            continue;
        }
        match settings.apply(&tokens, true) {
            Ok(()) => {
                println!("{}", settings.describe());
                let missing = settings.missing_required();
                if missing.is_empty() {
                    println!("参数已齐全：直接按回车开始转换，或继续输入参数修改（后输入的覆盖先前的）。");
                } else {
                    println!("还需要输入：{}（继续输入参数，后输入的覆盖先前的）", missing.join(" "));
                }
            }
            Err(e) => eprintln!("[ERROR] {e}"), // 这一行整体不生效，当前参数保持不变
        }
    }
}
