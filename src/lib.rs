// litecapper 库入口：暴露领域模块供二进制与集成测试使用。
// main.rs 只做入口与 UI 回调接线，业务逻辑在此。
pub mod annotate;
pub mod app;
pub mod capture;
pub mod diagnostics;
pub mod export;
pub mod picker;
pub mod pin;
pub mod platform;
pub mod region;
pub mod settings;
pub mod stitch;
