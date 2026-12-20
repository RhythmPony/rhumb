// 交互模式：无参数启动（如双击 exe）时进入。窗口里始终只有一块“参数界面”：
//   每次输入参数后清屏并重绘这块界面（用法 + 当前参数与默认值 + 状态提示 + 输入提示符），不会一段一段往下堆
//   转换完成后结果显示在参数界面里（“上次转换结果”），界面继续等待输入：改参数再按回车就是下一次转换，输入 q 或关闭窗口才退出
//   帮助会临时占满屏幕，按回车后回到参数界面
// 不是在真正的终端里运行时（如被管道重定向，测试就是这种情况；VS Code 调试默认的“调试控制台”也不是终端）不清屏、不暂停，只是依次打印
use rhumb::cli::{self, Settings};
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
fn pause(tty: bool) {
    if tty {
        print!("\n按回车返回参数界面……");
        let _ = io::stdout().flush();
        let _ = read_line();
    }
}

// 绘制参数界面：用法与“更多帮助请输入?” + 当前参数表 + 状态提示 + 输入提示符
fn draw(settings: &Settings, last_result: &str, status: &str, tty: bool) {
    if tty {
        clear_screen();
    }
    println!("{}", cli::usage_line());
    println!("更多帮助请输入?\n");
    println!("{}", settings.describe());
    if !last_result.is_empty() {
        println!("上次转换结果：\n{}\n", last_result.trim_end());
    }
    if !status.is_empty() {
        println!("{status}");
    }
    let missing = settings.missing_required();
    if missing.is_empty() {
        println!("参数已齐全：直接按回车开始转换，或继续输入参数修改（后输入的覆盖先前的）。");
    } else {
        println!("还需要输入：{}（继续输入参数，后输入的覆盖先前的）", missing.join(" "));
    }
    println!("回车：开始转换    ?：帮助    q：退出");
    print!("\n> ");
    let _ = io::stdout().flush(); // 提示符没有换行，必须手动刷新才会立刻显示
}

// 交互循环：一行输入 → 合并进当前参数并刷新界面；空行 → 开始转换；? → 帮助；q → 退出
pub fn run() {
    // 输出或输入任意一端连着真正的控制台就刷新界面；两端都是管道/重定向（测试、VS Code 调试控制台）时只依次打印
    let tty = io::stdout().is_terminal() || io::stdin().is_terminal();
    let mut settings = Settings::new();
    let mut status = String::new(); // 显示在界面上的一行提示（上一次输入的错误等）
    let mut last_result = String::new(); // 上一次转换的结果摘要或错误，一直显示到下一次转换覆盖它
    loop {
        draw(&settings, &last_result, &status, tty);
        status.clear();
        let Some(line) = read_line() else { break };
        // q / quit / exit：退出
        if ["q", "quit", "exit"].iter().any(|w| line.eq_ignore_ascii_case(w)) {
            break;
        }
        // 空行：参数齐全就开始转换，缺什么就在界面上提示
        if line.is_empty() {
            match settings.to_args() {
                Ok(args) => {
                    if tty {
                        clear_screen();
                    }
                    println!("正在转换……");
                    let _ = io::stdout().flush();
                    // 结果不在这里打印，而是留给下一次绘制参数界面时显示；然后继续等待下一次输入
                    last_result = match crate::convert_text(&args) {
                        Ok(text) => text,
                        Err(e) => format!("[ERROR] {e}"),
                    };
                }
                Err(e) => status = format!("[ERROR] {e}"),
            }
            continue;
        }
        let mut tokens = match cli::split_line(&line) {
            Ok(t) => t,
            Err(e) => {
                status = format!("[ERROR] {e}");
                continue;
            }
        };
        // 用户把整条命令粘贴过来（以 rhumb / rhumb.exe 开头）时，忽略程序名
        if tokens.first().map(|t| t.eq_ignore_ascii_case("rhumb") || t.eq_ignore_ascii_case("rhumb.exe")).unwrap_or(false) {
            tokens.remove(0);
        }
        // 帮助：? 显示完整帮助；? 后跟参数名则只显示这些参数的详细说明；看完按回车回到参数界面
        if tokens.first().map(String::as_str) == Some("?") {
            if tty {
                clear_screen();
            }
            if tokens.len() == 1 {
                cli::print_help();
            } else if let Err(e) = cli::print_option_help(&tokens[1..]) {
                eprintln!("[ERROR] {e}");
            }
            pause(tty);
            continue;
        }
        if let Err(e) = settings.apply(&tokens, true) {
            status = format!("[ERROR] {e}"); // 这一行整体不生效，当前参数保持不变
        }
    }
}
