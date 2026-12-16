// 关于信息的纯逻辑测试：许可证全文嵌入、许可证名称与版本号（CI 任意平台可跑）。

use litecapper::app::about::{self, PROJECT_LICENSE_TEXT};

#[test]
fn embedded_license_text_contains_polyform_full_clauses() {
    assert_eq!(about::PROJECT_LICENSE_NAME, "PolyForm Noncommercial 1.0.0");
    assert_eq!(
        PROJECT_LICENSE_TEXT,
        include_str!("../LICENSE"),
        "关于界面展示的全文应与仓库 LICENSE 一致"
    );
    assert!(PROJECT_LICENSE_TEXT.contains("PolyForm Noncommercial License 1.0.0"));
    assert!(
        PROJECT_LICENSE_TEXT.contains("https://polyformproject.org/licenses/noncommercial/1.0.0")
    );
    assert!(PROJECT_LICENSE_TEXT.contains("Required Notice:"));
    assert!(PROJECT_LICENSE_TEXT.contains("Definitions"));
    assert!(
        PROJECT_LICENSE_TEXT.len() > 4_000,
        "应包含完整许可证条款而非摘要"
    );
}

#[test]
fn project_version_matches_package_version() {
    assert_eq!(about::project_version(), env!("CARGO_PKG_VERSION"));
    assert!(!about::project_version().is_empty());
}
