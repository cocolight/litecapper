//! 二进制壳层自动测试共用的无窗口 Slint 后端；每个测试线程各自初始化，不启动真实桌面。

pub(crate) fn init_backend() {
    i_slint_backend_testing::init_no_event_loop();
}
