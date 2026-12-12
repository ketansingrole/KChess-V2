use super::*;

fn code_after_tests(files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, text) in files {
        let lines: Vec<&str> = text.lines().collect();
        let (mut tested, mut index) = (false, 0);
        while let Some(line) = lines.get(index) {
            let test_module = *line == "#[cfg(test)]"
                && lines
                    .get(index + 1)
                    .is_some_and(|next| next.starts_with("mod ") && next.ends_with('{'));
            if test_module {
                tested = true;
                index = module_end(&lines, index + 2);
            } else if tested && starts_item(line) {
                found.push(format!("{path}:{}", index + 1));
                while lines.get(index).is_some_and(|line| line.starts_with("#[")) {
                    index += 1;
                }
            }
            index += 1;
        }
    }
    found
}

fn module_end(lines: &[&str], from: usize) -> usize {
    let mut raw = false;
    for (index, line) in lines.iter().enumerate().skip(from) {
        if raw {
            raw = !line.contains("\"#");
        } else if *line == "}" {
            return index;
        } else if let Some(at) = line.find("r#\"") {
            raw = !line[at + 3..].contains("\"#");
        }
    }
    lines.len()
}

fn starts_item(line: &str) -> bool {
    !line.is_empty() && !line.starts_with([' ', '\t', '}', ')', ']']) && !line.starts_with("//")
}

#[test]
fn every_test_module_comes_after_the_code() {
    let repo = root();
    let mut files = Vec::new();
    for dir in ["apps", "crates", "tooling"] {
        sources_under(&repo, dir, &mut files).unwrap();
    }
    assert!(files.len() > 100, "only {} sources found", files.len());
    let found = code_after_tests(&files);
    assert!(found.is_empty(), "code after a test module: {found:?}");
}
