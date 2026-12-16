// 关于界面所需的应用信息与许可证全文（ROADMAP #8）。
// 许可证全文在编译期从仓库 LICENSE 嵌入，避免文档副本漂移。

/// 应用名称。
pub const PROJECT_NAME: &str = "Litecapper";

/// 项目许可证名称（与 Cargo.toml 的 license 字段对应）。
pub const PROJECT_LICENSE_NAME: &str = "PolyForm Noncommercial 1.0.0";

/// 项目许可证全文（编译期嵌入仓库根目录 LICENSE）。
pub const PROJECT_LICENSE_TEXT: &str = include_str!("../../LICENSE");

/// 当前应用版本，取自 Cargo.toml 的 `[package].version`。
pub fn project_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
