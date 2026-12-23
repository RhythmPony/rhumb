// 交互模式：双击 exe 或在终端中运行时进入；命令行参数视为输入的第一行
//   参数界面从上到下：参数表、上一次执行结果、缺少的必需参数与错误信息、操作提示
//   按回车开始转换，结束后显示结果，再按回车返回参数界面；输入 q 或关闭窗口才退出
//   帮助会临时占满屏幕，按回车后回到参数界面
// 不是在真正的终端里运行时（如管道重定向，测试就是这种情况）不清屏、不暂停，只是依次打印
use rhumb::{
    cli::{self, Settings},
    pipeline::Args,
};
use std::io::{self, BufRead, IsTerminal, Write};

// Windows：开启控制台的“虚拟终端处理”，之后控制台（传统窗口和 Windows Terminal 都一样）就能识别 ANSI 清屏序列
// 只用到 kernel32 的三个函数，直接声明即可，不必引入额外的库
#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    type Handle = *mut c_void;
    extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> Handle;
        fn GetConsoleMode(h: Handle, mode: *mut u32) -> i32;
        fn SetConsoleMode(h: Handle, mode: u32) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32; // 标准输出句柄的编号
    const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;

    // 开启成功（或本来就开着）返回 true
    pub fn enable_vt() -> bool {
        unsafe {
            let h = GetStdHandle(STD_OUTPUT_HANDLE);
            let mut mode = 0u32;
            if GetConsoleMode(h, &mut mode) == 0 {
                return false; // 标准输出不是控制台
            }
            if mode & ENABLE_VIRTUAL_TERMINAL_PROCESSING != 0 {
                return true;
            }
            SetConsoleMode(h, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING) != 0
        }
    }
}

// 清屏并把光标移到左上角：用 ANSI 序列（清除整个屏幕和滚动缓冲区，所以窗口里不会留下旧的界面）
// Windows 先开启虚拟终端处理；开启失败时退回 cmd 的 cls
fn clear_screen() {
    let _ = io::stdout().flush(); // 先把已经打印的内容送出去，保证顺序
    #[cfg(windows)]
    {
        if !win::enable_vt() {
            let _ = std::process::Command::new("cmd").args(["/C", "cls"]).status();
            return;
        }
    }
    print!("\x1b[2J\x1b[3J\x1b[H");
    let _ = io::stdout().flush();
}

// 读一行输入；输入结束（Ctrl+Z / 管道关闭）或读取失败返回 None
fn read_line() -> Option<String> {
    let mut line = String::new();
    match io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim().to_string()),
    }
}

// 在终端里让用户看完屏幕上的内容再返回参数界面
fn pause() {
    if io::stdin().is_terminal() {
        print!("\n按回车返回参数界面……");
        let _ = io::stdout().flush();
        let _ = read_line();
    }
}

fn draw(settings: &Settings, last: &str, status: &str, tty: bool) {
    if tty {
        clear_screen();
    }
    println!("{}\n", cli::usage_line());
    println!("{}", settings.describe());
    if !last.is_empty() {
        println!("{last}");
    }
    let missing = settings.missing_required();
    if !missing.is_empty() {
        println!("缺少必需参数：{}", missing.join(" "));
    }
    if !status.is_empty() {
        println!("{status}");
    }
    println!("\n回车：执行    ?：帮助    q：退出");
    print!("> ");
    let _ = io::stdout().flush(); // 提示符没有换行，必须手动刷新才会立刻显示
}

// 交互循环：一行输入 → 合并进当前参数并刷新界面；空行 → 开始转换；? → 帮助；q → 退出
pub fn run(initial: Vec<String>) {
    // 输出或输入任意一端连着真正的控制台就刷新界面
    let tty = io::stdout().is_terminal() || io::stdin().is_terminal();
    let mut settings = Settings::new();
    let (mut last, mut status) = (String::new(), String::new());
    // 命令行参数作为第一行输入处理
    let mut pending = Some(initial).filter(|t| !t.is_empty());
    loop {
        let mut tokens = match pending.take() {
            Some(t) => t,
            None => {
                draw(&settings, &last, &status, tty);
                status.clear();
                let Some(line) = read_line() else { break };
                if line.is_empty() {
                    match settings.to_args() {
                        Ok(args) => last = execute(&args, tty),
                        // 缺少必需参数时界面上已有提示，不重复报错
                        Err(e) if settings.missing_required().is_empty() => {
                            status = format!("[ERROR] {e}")
                        }
                        Err(_) => {}
                    }
                    continue;
                }
                match cli::split_line(&line) {
                    Ok(t) => t,
                    Err(e) => {
                        status = format!("[ERROR] {e}");
                        continue;
                    }
                }
            }
        };
        // 用户把整条命令粘贴过来（以 rhumb / rhumb.exe 开头）时，忽略程序名
        if tokens.first().is_some_and(|t| t.eq_ignore_ascii_case("rhumb") || t.eq_ignore_ascii_case("rhumb.exe")) {
            tokens.remove(0);
        }
        match tokens.as_slice() {
            [word] if ["q", "quit", "exit"].iter().any(|w| word.eq_ignore_ascii_case(w)) => break,
            // ? 显示完整帮助；? 后跟参数名则只显示这些参数的详细说明
            [first, names @ ..] if first == "?" => {
                if tty {
                    clear_screen();
                }
                if names.is_empty() {
                    cli::print_help();
                } else if let Err(e) = cli::print_option_help(names) {
                    eprintln!("[ERROR] {e}");
                }
                pause();
            }
            _ => {
                if let Err(e) = settings.apply(&tokens, true) {
                    status = format!("[ERROR] {e}"); // 这一行整体不生效，当前参数保持不变
                }
            }
        }
    }
}

// 执行一次转换并显示结果，返回一行结果摘要
fn execute(args: &Args, tty: bool) -> String {
    if tty {
        clear_screen();
    }
    println!("正在转换……");
    let _ = io::stdout().flush();
    let outcome = match crate::convert_text(args) {
        Ok(text) => {
            println!("{}", text.trim_end());
            "成功"
        }
        Err(e) => {
            eprintln!("[ERROR] {e}");
            "失败"
        }
    };
    let summary = format!("上一次执行结果：{outcome}（输出名称 {}）", args.name);
    println!("\n{summary}");
    pause();
    summary
}
