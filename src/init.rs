use console::style;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

fn sanitize_name(name: &str) -> String {
    let clean: String = name
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = clean.trim_matches('-');
    if trimmed.is_empty() {
        "my-app".to_string()
    } else {
        trimmed.to_string()
    }
}

fn prompt_input(label: &str, default: &str) -> String {
    print!("{} [{}]: ", style(label).bold(), style(default).cyan());
    io::stdout().flush().unwrap_or(());

    let mut input = String::new();
    if io::stdin().read_line(&mut input).is_ok() {
        let trimmed = input.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    default.to_string()
}

pub fn init(
    path_arg: Option<&str>,
    name_arg: Option<&str>,
    runtime_arg: Option<&str>,
    runtime_ver_arg: Option<&str>,
    entrypoint_arg: Option<&str>,
    force: bool,
    yes: bool,
) -> Result<PathBuf, String> {
    let target_dir = match path_arg {
        Some(p) => PathBuf::from(p),
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };

    let target_dir = if target_dir.is_relative() {
        std::env::current_dir()
            .map(|cwd| cwd.join(&target_dir))
            .unwrap_or(target_dir)
    } else {
        target_dir
    };

    if !target_dir.is_dir() {
        fs::create_dir_all(&target_dir)
            .map_err(|e| format!("Failed to create directory {}: {e}", target_dir.display()))?;
    }

    let config_path = target_dir.join("boxconfig.yml");
    let alt_config_path = target_dir.join("boxconfig.yaml");

    if (config_path.exists() || alt_config_path.exists()) && !force {
        return Err(format!(
            "boxconfig.yml already exists in {}. Use --force to overwrite.",
            target_dir.display()
        ));
    }

    // 1. Detect default package name
    let dir_name = target_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("my-app");
    let mut detected_name = sanitize_name(dir_name);
    let mut detected_version = "1.0.0".to_string();
    let mut detected_runtime = "node".to_string();
    let mut detected_entrypoint = String::new();

    // Check package.json
    let package_json_path = target_dir.join("package.json");
    if package_json_path.is_file() {
        detected_runtime = "node".to_string();
        if let Ok(content) = fs::read_to_string(&package_json_path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(n) = val.get("name").and_then(|v| v.as_str()) {
                    detected_name = sanitize_name(n);
                }
                if let Some(v) = val.get("version").and_then(|v| v.as_str()) {
                    detected_version = v.to_string();
                }
                if let Some(main) = val.get("main").and_then(|v| v.as_str()) {
                    detected_entrypoint = main.to_string();
                }
            }
        }
    }

    // Check Python project indicators if not explicitly package.json
    let req_txt = target_dir.join("requirements.txt");
    let pyproject = target_dir.join("pyproject.toml");
    let is_python_project = req_txt.is_file() || pyproject.is_file();

    if is_python_project && !package_json_path.is_file() {
        detected_runtime = "python".to_string();
    }

    // 2. Detect entrypoint if not found in package.json
    if detected_entrypoint.is_empty() {
        let node_candidates = [
            "index.js",
            "src/index.js",
            "index.ts",
            "src/index.ts",
            "app.js",
            "src/app.js",
            "server.js",
            "src/server.js",
        ];
        let py_candidates = [
            "main.py",
            "src/main.py",
            "app.py",
            "src/app.py",
            "run.py",
            "server.py",
        ];

        let candidates = if detected_runtime == "python" {
            py_candidates.as_slice()
        } else {
            node_candidates.as_slice()
        };

        for candidate in candidates {
            if target_dir.join(candidate).is_file() {
                detected_entrypoint = candidate.to_string();
                break;
            }
        }

        if detected_entrypoint.is_empty() {
            // Check across runtimes if not found
            let other_candidates = if detected_runtime == "python" {
                node_candidates.as_slice()
            } else {
                py_candidates.as_slice()
            };

            for candidate in other_candidates {
                if target_dir.join(candidate).is_file() {
                    detected_entrypoint = candidate.to_string();
                    detected_runtime = if candidate.ends_with(".py") {
                        "python".to_string()
                    } else {
                        "node".to_string()
                    };
                    break;
                }
            }
        }

        if detected_entrypoint.is_empty() {
            detected_entrypoint = if detected_runtime == "python" {
                "main.py".to_string()
            } else {
                "index.js".to_string()
            };
        }
    }

    let default_runtime_version = if detected_runtime == "python" {
        "3.12"
    } else {
        "20"
    };

    // 3. Resolve final values (args > interactive prompts > detected defaults)
    let final_name = if let Some(n) = name_arg {
        sanitize_name(n)
    } else if yes {
        detected_name
    } else {
        prompt_input("Package name", &detected_name)
    };

    let final_version = if yes {
        detected_version
    } else {
        prompt_input("Version", &detected_version)
    };

    let final_runtime = if let Some(r) = runtime_arg {
        r.to_lowercase()
    } else if yes {
        detected_runtime
    } else {
        let r = prompt_input("Runtime (node/python)", &detected_runtime).to_lowercase();
        if r != "node" && r != "python" {
            "node".to_string()
        } else {
            r
        }
    };

    let detected_ver_for_rt = if final_runtime == "python" {
        "3.12"
    } else {
        "20"
    };

    let final_runtime_version = if let Some(v) = runtime_ver_arg {
        v.to_string()
    } else if yes {
        detected_ver_for_rt.to_string()
    } else {
        prompt_input("Runtime version", detected_ver_for_rt)
    };

    let final_entrypoint = if let Some(e) = entrypoint_arg {
        e.to_string()
    } else if yes {
        detected_entrypoint
    } else {
        prompt_input("Entrypoint", &detected_entrypoint)
    };

    // 4. Generate boxconfig.yml content
    let content = format!(
        r#"name: {name}
version: {version}
entrypoint: {entrypoint}

runtime:
  type: {runtime} # node ou python
  version: "{runtime_version}"

protect: false

# workdir: .
# env_schema: .env.example
# server: 3000
# volumes:
#   - name: {name}-data
#     target: data
# include:
#   - src/
"#,
        name = final_name,
        version = final_version,
        entrypoint = final_entrypoint,
        runtime = final_runtime,
        runtime_version = final_runtime_version,
    );

    fs::write(&config_path, content)
        .map_err(|e| format!("Failed to write {}: {e}", config_path.display()))?;

    println!(
        "{} Created {}",
        style("✔").green().bold(),
        style(config_path.display()).cyan()
    );
    println!(
        "  Run '{}' to package your application.",
        style("box build").bold()
    );

    Ok(config_path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_init_basic_yes() {
        let dir = tempdir().unwrap();
        let path = dir.path().to_str().unwrap();

        let config_file = init(
            Some(path),
            Some("my-cool-app"),
            Some("node"),
            Some("20"),
            Some("src/index.js"),
            false,
            true,
        )
        .unwrap();
        assert!(config_file.exists());

        let content = fs::read_to_string(&config_file).unwrap();
        assert!(content.contains("name: my-cool-app"));
        assert!(content.contains("entrypoint: src/index.js"));
        assert!(content.contains("type: node"));
        assert!(content.contains("version: \"20\""));
    }

    #[test]
    fn test_init_detect_package_json() {
        let dir = tempdir().unwrap();
        let pkg_json = dir.path().join("package.json");
        fs::write(
            &pkg_json,
            r#"{"name": "detected-node", "version": "2.1.0", "main": "dist/bundle.js"}"#,
        )
        .unwrap();

        let config_file = init(
            Some(dir.path().to_str().unwrap()),
            None,
            None,
            None,
            None,
            false,
            true,
        )
        .unwrap();
        let content = fs::read_to_string(&config_file).unwrap();
        assert!(content.contains("name: detected-node"));
        assert!(content.contains("version: 2.1.0"));
        assert!(content.contains("entrypoint: dist/bundle.js"));
        assert!(content.contains("type: node"));
    }

    #[test]
    fn test_init_detect_python() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("main.py"), "print('hello')").unwrap();

        let config_file = init(
            Some(dir.path().to_str().unwrap()),
            None,
            None,
            None,
            None,
            false,
            true,
        )
        .unwrap();
        let content = fs::read_to_string(&config_file).unwrap();
        assert!(content.contains("entrypoint: main.py"));
        assert!(content.contains("type: python"));
        assert!(content.contains("version: \"3.12\""));
    }

    #[test]
    fn test_init_already_exists_fails_without_force() {
        let dir = tempdir().unwrap();
        let path = dir.path().to_str().unwrap();

        init(Some(path), None, None, None, None, false, true).unwrap();
        let res = init(Some(path), None, None, None, None, false, true);
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("already exists"));

        // With force, it succeeds
        let res_force = init(Some(path), None, None, None, None, true, true);
        assert!(res_force.is_ok());
    }
}
