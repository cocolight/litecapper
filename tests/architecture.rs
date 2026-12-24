// 架构防倒退测试：只读源码约定，不依赖 Slint 生成代码或外部库。
use std::fs;
use std::path::{Path, PathBuf};

fn rust_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|err| panic!("读取目录 {} 失败：{err}", dir.display()));
    for entry in entries {
        let path = entry.expect("读取目录项失败").path();
        if path.is_dir() {
            rust_files_recursive(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn relative(path: &Path) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

#[test]
fn library_code_does_not_reference_slint_or_shell() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![root.join("src/lib.rs")];
    for area in [
        "app", "annotate", "capture", "export", "picker", "pin", "platform", "region", "settings",
        "stitch",
    ] {
        rust_files_recursive(&root.join("src").join(area), &mut files);
    }

    let forbidden = [
        "slint::",
        "use slint",
        "include_modules!",
        "crate::shell",
        "super::shell",
    ];
    let mut violations = Vec::new();
    for file in files {
        let source = fs::read_to_string(&file).expect("读取库源码失败");
        let name = relative(&file);
        for (index, line) in source.lines().enumerate() {
            for pattern in forbidden {
                if line.contains(pattern) {
                    violations.push(format!(
                        "{}:{} 命中 `{pattern}`：{}",
                        name,
                        index + 1,
                        line.trim()
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "库与领域代码不得依赖 Slint 或 shell：\n{}",
        violations.join("\n")
    );
}

#[test]
fn shell_code_uses_explicit_imports() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files_recursive(&root.join("src/shell"), &mut files);

    let mut violations = Vec::new();
    for file in files {
        let source = fs::read_to_string(&file).expect("读取 shell 源码失败");
        let name = relative(&file);
        for (index, line) in source.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("use super::*") || trimmed.starts_with("use crate::*") {
                violations.push(format!("{}:{}：{}", name, index + 1, trimmed));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "shell 子模块必须显式导入，不得使用 `use super::*` 或 `use crate::*`：\n{}",
        violations.join("\n")
    );
}
