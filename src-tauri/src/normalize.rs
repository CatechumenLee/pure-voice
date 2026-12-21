use anyhow::{bail, Context, Result};
use regex::Regex;

enum Rule {
    Literal(String, String),
    Regex(Regex, String),
}
pub struct Rules(Vec<Rule>);

impl Rules {
    pub fn parse(text: &str) -> Result<Self> {
        let mut rules = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let error = || format!("热词规则第 {} 行格式无效", index + 1);
            if let Some(pattern) = line.strip_prefix("re:/") {
                let end = pattern
                    .char_indices()
                    .find(|(i, ch)| {
                        *ch == '/'
                            && pattern[..*i]
                                .bytes()
                                .rev()
                                .take_while(|b| *b == b'\\')
                                .count()
                                % 2
                                == 0
                            && pattern[*i + 1..].trim_start().starts_with("=>")
                    })
                    .map(|(i, _)| i)
                    .with_context(error)?;
                let replacement = pattern[end + 1..]
                    .trim_start()
                    .strip_prefix("=>")
                    .unwrap()
                    .trim();
                if end == 0 {
                    bail!("{}", error());
                }
                let regex = Regex::new(&pattern[..end]).with_context(error)?;
                rules.push(Rule::Regex(regex, replacement.into()));
            } else {
                let (from, to) = line.split_once("=>").with_context(error)?;
                if from.trim().is_empty() {
                    bail!("{}", error());
                }
                rules.push(Rule::Literal(from.trim().into(), to.trim().into()));
            }
        }
        Ok(Self(rules))
    }

    pub fn apply(&self, text: &str, strip_period: bool) -> String {
        let mut result = text.trim().to_owned();
        for rule in &self.0 {
            result = match rule {
                Rule::Literal(from, to) => result.replace(from, to),
                Rule::Regex(pattern, to) => pattern.replace_all(&result, to.as_str()).into_owned(),
            };
        }
        if strip_period {
            strip_trailing_period(&result).to_owned()
        } else {
            result
        }
    }
}

pub fn strip_trailing_period(text: &str) -> &str {
    text.trim_end().trim_end_matches('。').trim_end()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn applies_literal_and_regex_rules_in_order() {
        let rules = Rules::parse("# 纠错\n台粒 => 台历\nre:/([0-9]+) 号/ => $1号").unwrap();
        assert_eq!(rules.apply(" 台粒 12 号。 ", true), "台历 12号");
        assert!(Rules::parse("re:/[/ => x").is_err());
    }
    #[test]
    fn only_removes_final_chinese_period() {
        let rules = Rules::parse("").unwrap();
        for text in ["真的吗？", "很好！", "这样...", "第一句。第二句"] {
            assert_eq!(rules.apply(text, true), text);
        }
        assert_eq!(rules.apply("最后一句。", false), "最后一句。");
    }
}
