// litecapper 入口：只声明生成 UI、装配桌面外壳并运行事件循环。
slint::include_modules!();

mod shell;

fn main() {
    shell::run();
}
