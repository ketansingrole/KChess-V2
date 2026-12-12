use crate::util::Result;

const APP_STORE_CONNECT_MOST_CHARACTERS: usize = 4000;

const PLAIN_LOOK_ALIKES: &[(char, char)] = &[('✕', '×'), ('✖', '×'), ('✗', '×')];

fn app_store_connect_refuses(c: char) -> bool {
    matches!(c as u32,
        0x2600..=0x27BF | 0x2B00..=0x2BFF
        | 0x1F000..=0x1FAFF
        | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF | 0x200D | 0x20E3
        | 0xE000..=0xF8FF | 0xF0000..=0x10FFFF)
}

pub fn plain(notes: &str) -> Result<String> {
    let mut lines = Vec::new();
    for line in notes.lines() {
        let line = match line.strip_prefix('#') {
            Some(heading) => heading.trim_start_matches('#').trim_start(),
            None => line,
        };
        lines.push(kchess_delta::notes::plain(line));
    }
    let text: String = lines
        .join("\n")
        .trim()
        .chars()
        .map(|c| {
            PLAIN_LOOK_ALIKES
                .iter()
                .find(|(symbol, _)| *symbol == c)
                .map_or(c, |(_, plain)| *plain)
        })
        .collect();
    if let Some(c) = text.chars().find(|&c| app_store_connect_refuses(c)) {
        return Err(format!(
            "The release notes have {c:?} (U+{:04X}), which App Store Connect refuses. Write it \
             in words in {}, or give it a plain look-alike in tooling/xtask/src/store_notes.rs.",
            c as u32,
            kchess_delta::notes::FILE
        ));
    }
    let text = if text.is_empty() {
        "Improvements and fixes.".to_string()
    } else {
        text
    };
    Ok(text
        .chars()
        .take(APP_STORE_CONNECT_MOST_CHARACTERS)
        .collect())
}

pub fn run(args: &[String]) -> Result {
    let [input, output] = args else {
        return Err("store-notes needs the notes file and the file to write.".into());
    };
    let notes = std::fs::read_to_string(input).map_err(|cause| format!("{input}: {cause}"))?;
    std::fs::write(output, plain(&notes)?).map_err(|cause| format!("{output}: {cause}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_close_button_symbol_becomes_a_plain_cross() {
        let notes = "- **Settings in a window of its own**: Close it with ✕ or Escape.";
        assert_eq!(
            plain(notes).unwrap(),
            "- Settings in a window of its own: Close it with × or Escape."
        );
    }

    #[test]
    fn every_section_of_whats_new_goes_to_the_store() {
        let notes =
            std::fs::read_to_string(crate::util::root().join(kchess_delta::notes::FILE)).unwrap();
        for section in notes.split("\n## ").skip(1) {
            let heading = section.lines().next().unwrap_or_default();
            if let Err(error) = plain(section) {
                panic!("## {heading}: {error}");
            }
        }
    }
}
