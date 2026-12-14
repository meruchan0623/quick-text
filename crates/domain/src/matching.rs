use crate::*;
use regex::{Regex, RegexBuilder, RegexSet, RegexSetBuilder};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::fmt;

#[derive(Clone)]
struct CompiledLiteral {
    raw: String,
    char_count: usize,
    folded_chars: Option<Vec<char>>,
}

impl CompiledLiteral {
    fn new(raw: String, ignore_case: bool) -> Self {
        let char_count = raw.chars().count();
        let folded_chars = if ignore_case {
            Some(raw.chars().flat_map(|c| c.to_lowercase()).collect())
        } else {
            None
        };
        Self {
            raw,
            char_count,
            folded_chars,
        }
    }

    /// Returns `(start_byte, matched_char_count)` when `input` ends with this literal.
    fn match_suffix(&self, input: &str) -> Option<(usize, usize)> {
        match &self.folded_chars {
            None => {
                if input.ends_with(&self.raw) {
                    Some((input.len() - self.raw.len(), self.char_count))
                } else {
                    None
                }
            }
            Some(folded) => {
                let mut remaining = folded.len();
                if remaining == 0 {
                    return None;
                }
                let mut matched_chars = 0;
                for (start, ch) in input.char_indices().rev() {
                    matched_chars += 1;
                    for fc in ch.to_lowercase().rev() {
                        if remaining == 0 {
                            return None;
                        }
                        remaining -= 1;
                        if folded[remaining] != fc {
                            return None;
                        }
                    }
                    if remaining == 0 {
                        return Some((start, matched_chars));
                    }
                }
                None
            }
        }
    }
}

#[derive(Clone)]
pub struct CompiledRule {
    pub rule: Rule,
    regex: Option<Regex>,
    literal: Option<CompiledLiteral>,
    pub(crate) lower_literal: Option<String>,
    regex_set_slot: Option<usize>,
    order: usize,
}
/// The compiled patterns are built from the abbreviation, so they are redacted too (B-09).
impl fmt::Debug for CompiledRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn pattern(regex: &Option<Regex>) -> Option<Redacted<'_>> {
            regex.as_ref().map(|regex| Redacted(regex.as_str()))
        }
        f.debug_struct("CompiledRule")
            .field("rule", &self.rule)
            .field("regex", &pattern(&self.regex))
            .field(
                "literal",
                &self.literal.as_ref().map(|lit| Redacted(lit.raw.as_str())),
            )
            .field(
                "lower_literal",
                &self.lower_literal.as_deref().map(Redacted),
            )
            .field("order", &self.order)
            .finish()
    }
}
impl CompiledRule {
    /// Position of the rule in the configured list.
    pub fn order(&self) -> usize {
        self.order
    }
    pub fn priority(&self) -> MatchPriority {
        MatchPriority::of(&self.rule, self.order)
    }
    /// The same rule at another position: team phrases are compiled on their own and then
    /// appended after the personal rules (`cloud::merge_cloud`).
    pub(crate) fn at_order(mut self, order: usize) -> Self {
        self.order = order;
        self
    }
}
/// S-17 priority between rules that match the same input; the smallest value wins.
///
/// Three tiers, as in Quicker 2.3.1: literal triggers before regex triggers; within a kind,
/// the longer configured trigger (literal text or regex source, in characters) first;
/// then the earlier rule in the list. `order` is unique per rule, so this is a total order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MatchPriority {
    pub regex: bool,
    pub length: usize,
    pub order: usize,
}
impl MatchPriority {
    pub fn of(rule: &Rule, order: usize) -> Self {
        Self {
            regex: rule.match_spec.kind == MatchKind::Regex,
            length: rule.match_spec.value.chars().count(),
            order,
        }
    }
    /// Same kind and same configured length: only the list order separates the two rules,
    /// which is the conflict reported through `MatchResult::tied_rule_ids`.
    pub fn ties_with(&self, other: &Self) -> bool {
        self.regex == other.regex && self.length == other.length
    }
}
impl Ord for MatchPriority {
    fn cmp(&self, other: &Self) -> Ordering {
        self.regex
            .cmp(&other.regex)
            .then(other.length.cmp(&self.length))
            .then(self.order.cmp(&other.order))
    }
}
impl PartialOrd for MatchPriority {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
#[derive(Debug, Clone)]
pub struct CompiledConfig {
    pub config: Config,
    pub rules: Vec<CompiledRule>,
    regex_set: Option<(RegexSet, Vec<usize>)>,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchResult {
    pub rule_id: String,
    pub matched: String,
    pub captures: Vec<Option<String>>,
    pub erase_chars: usize,
    pub parameter: Option<String>,
    pub consume_terminator: bool,
    pub revision: u64,
    /// Other rules that matched in the same priority tier and lost only on list order
    /// (S-17), in list order. The runtime records these as a conflict for the health page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tied_rule_ids: Vec<String>,
}
/// The matched input, captures and parameter are typed text and are redacted (B-09).
impl fmt::Debug for MatchResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let captures: Vec<_> = self
            .captures
            .iter()
            .map(|capture| capture.as_deref().map(Redacted))
            .collect();
        f.debug_struct("MatchResult")
            .field("rule_id", &self.rule_id)
            .field("matched", &Redacted(&self.matched))
            .field("captures", &captures)
            .field("erase_chars", &self.erase_chars)
            .field("parameter", &self.parameter.as_deref().map(Redacted))
            .field("consume_terminator", &self.consume_terminator)
            .field("revision", &self.revision)
            .field("tied_rule_ids", &self.tied_rule_ids)
            .finish()
    }
}
fn diag(code: &str, message: impl Into<String>, path: &str) -> Diagnostic {
    Diagnostic::error(code, message, SourceSpan::default()).at(path)
}
fn capture_indices(template: &str) -> Result<Vec<usize>, String> {
    let mut captures = vec![];
    let mut remaining = template;
    while let Some(start) = remaining.find("{$") {
        remaining = &remaining[start + 2..];
        let end = remaining.find('}').ok_or("Unclosed capture template")?;
        let index = remaining[..end]
            .parse::<usize>()
            .map_err(|_| "Capture placeholder must be {$N}")?;
        if index == 0 {
            return Err("Capture template requires group 1 or above".into());
        }
        captures.push(index);
        remaining = &remaining[end + 1..];
    }
    Ok(captures)
}
/// Encodes UTF-8 bytes of capture values once. Literal template text is unchanged.
pub fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
pub fn resolve_parameter(
    source: &ParameterSource,
    matched: &str,
    captures: &[Option<String>],
) -> Result<Option<String>, String> {
    match source {
        ParameterSource::DefaultMatch => Ok(Some(matched.into())),
        ParameterSource::Fixed { value } => Ok(Some(value.clone())),
        ParameterSource::Null => Ok(None),
        ParameterSource::FirstCapture => captures
            .get(1)
            .and_then(Clone::clone)
            .map(Some)
            .ok_or("First capture did not participate".into()),
        ParameterSource::CaptureTemplate { template } => {
            capture_indices(template)?;
            let mut out = String::new();
            let mut tail = template.as_str();
            while let Some(start) = tail.find("{$") {
                out.push_str(&tail[..start]);
                let after = &tail[start + 2..];
                let end = after.find('}').ok_or("Unclosed capture template")?;
                let index: usize = after[..end].parse().map_err(|_| "Invalid capture")?;
                let capture = captures
                    .get(index)
                    .and_then(|s| s.as_ref())
                    .ok_or("Capture unavailable")?;
                out.push_str(&url_encode(capture));
                tail = &after[end + 1..];
            }
            out.push_str(tail);
            Ok(Some(out))
        }
    }
}
impl CompiledConfig {
    /// Constructs a compiled configuration with no active rules (e.g. safe-mode fallback).
    pub fn empty(config: Config) -> Self {
        Self {
            config,
            rules: Vec::new(),
            regex_set: None,
        }
    }
    pub fn match_input(
        &self,
        input: &str,
        terminator: Option<&str>,
        foreground: &ForegroundContext,
    ) -> Option<MatchResult> {
        if !self.config.enabled {
            return None;
        }
        let foreground_name = match foreground.platform {
            Platform::Windows => &foreground.process,
            Platform::Macos => &foreground.bundle_id,
        };
        if self
            .config
            .globals
            .blacklist
            .iter()
            .any(|p| p.eq_ignore_ascii_case(foreground_name))
        {
            return None;
        }
        let mut matches: Vec<(MatchPriority, MatchResult)> = vec![];
        let has_regex_set = self.regex_set.is_some();
        for compiled in &self.rules {
            if let Some(lit) = &compiled.literal {
                if !self.trigger_matches(&compiled.rule, terminator) {
                    continue;
                }
                let Some((start, erase_chars)) = lit.match_suffix(input) else {
                    continue;
                };
                let matched_str = &input[start..];
                if matched_str.is_empty() || !self.word_boundary_ok(&compiled.rule, input, start) {
                    continue;
                }
                let matched = matched_str.to_string();
                let captures = vec![Some(matched.clone())];
                if let Some(m) = self.build_match_result(compiled, matched, captures, erase_chars) {
                    matches.push(m);
                }
            } else if !has_regex_set {
                if let Some(re) = &compiled.regex {
                    if !self.trigger_matches(&compiled.rule, terminator) {
                        continue;
                    }
                    if let Some(m) = self.match_regex_rule(compiled, re, input) {
                        matches.push(m);
                    }
                }
            }
        }
        if terminator.is_some() {
            if let Some((set, indices)) = &self.regex_set {
                for slot in set.matches(input).into_iter() {
                    let compiled = indices
                        .get(slot)
                        .and_then(|&idx| self.rules.get(idx))
                        .filter(|r| r.regex_set_slot == Some(slot))
                        .or_else(|| self.rules.iter().find(|r| r.regex_set_slot == Some(slot)));
                    let Some(compiled) = compiled else {
                        continue;
                    };
                    if !self.trigger_matches(&compiled.rule, terminator) {
                        continue;
                    }
                    if let Some(re) = &compiled.regex {
                        if let Some(m) = self.match_regex_rule(compiled, re, input) {
                            matches.push(m);
                        }
                    }
                }
            }
        }
        matches.sort_by_key(|(priority, _)| *priority);
        let mut ranked = matches.into_iter();
        let (best, mut result) = ranked.next()?;
        result.tied_rule_ids = ranked
            .take_while(|(priority, _)| priority.ties_with(&best))
            .map(|(_, r)| r.rule_id)
            .collect();
        Some(result)
    }
    fn trigger_matches(&self, rule: &Rule, terminator: Option<&str>) -> bool {
        match rule.trigger_mode {
            TriggerMode::Immediate => terminator.is_none(),
            TriggerMode::Terminator => {
                let effective = rule
                    .terminator
                    .as_ref()
                    .map(|t| &t.keys)
                    .unwrap_or(&self.config.globals.terminators);
                terminator.is_some_and(|t| effective.iter().any(|x| x == t))
            }
        }
    }
    fn word_boundary_ok(&self, rule: &Rule, input: &str, start: usize) -> bool {
        // Word boundary is based on configured separators, not Rust's Unicode regex boundary.
        if rule.trigger_mode == TriggerMode::Terminator && start > 0 {
            let Some(before) = input[..start].chars().next_back() else {
                return false;
            };
            self.config.globals.word_separators.contains(before)
        } else {
            true
        }
    }
    fn match_regex_rule(
        &self,
        compiled: &CompiledRule,
        re: &Regex,
        input: &str,
    ) -> Option<(MatchPriority, MatchResult)> {
        let caps = re.captures(input)?;
        let full = caps.get(0)?;
        if full.as_str().is_empty() || !self.word_boundary_ok(&compiled.rule, input, full.start()) {
            return None;
        }
        let captures: Vec<_> = (0..caps.len())
            .map(|i| caps.get(i).map(|s| s.as_str().to_string()))
            .collect();
        let erase_chars = full.as_str().chars().count();
        self.build_match_result(compiled, full.as_str().into(), captures, erase_chars)
    }
    fn build_match_result(
        &self,
        compiled: &CompiledRule,
        matched: String,
        captures: Vec<Option<String>>,
        erase_chars: usize,
    ) -> Option<(MatchPriority, MatchResult)> {
        let rule = &compiled.rule;
        let parameter = resolve_parameter(&rule.parameter, &matched, &captures).ok()?;
        Some((
            compiled.priority(),
            MatchResult {
                rule_id: rule.id.clone(),
                matched,
                captures,
                erase_chars,
                parameter,
                consume_terminator: rule.terminator.as_ref().map(|t| t.consume).unwrap_or(true),
                revision: self.config.revision,
                tied_rule_ids: vec![],
            },
        ))
    }
    pub fn rule(&self, id: &str) -> Option<&Rule> {
        self.rules.iter().find(|r| r.rule.id == id).map(|r| &r.rule)
    }
}
pub fn compile_config(config: &Config) -> Result<CompiledConfig, Vec<Diagnostic>> {
    let mut errors = config_errors(config);
    let mut rules = vec![];
    let mut ids = BTreeSet::new();
    let positions = config.rule_positions();
    for (order, (rule, position)) in config.rules.iter().zip(positions).enumerate() {
        match compile_rule(rule, order, position, &mut ids) {
            Ok(Some(compiled)) => rules.push(compiled),
            Ok(None) => {}
            Err(rule_errors) => errors.extend(rule_errors),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let regex_set = build_regex_set(&mut rules);
    Ok(CompiledConfig {
        config: config.clone(),
        rules,
        regex_set,
    })
}
/// Result of [`compile_config_lenient`].
#[derive(Debug, Clone)]
pub struct LenientCompile {
    /// The whole configuration with every rule that compiled.
    pub compiled: CompiledConfig,
    /// IDs of enabled rules that did not compile and stay off at runtime, in list order.
    /// Together with [`Config::unreadable_rules`] these are the `rules_skipped` problem.
    pub skipped_rule_ids: Vec<String>,
    /// Why: the diagnostics [`compile_config`] reports for those rules (and for disabled
    /// rules with an empty or duplicate ID, which are off anyway).
    pub diagnostics: Vec<Diagnostic>,
}
/// Compiles rule by rule for loading stored configuration (B-43, `load_or_fallback`): a rule
/// that does not compile is only switched off at runtime. Errors that concern the whole
/// configuration (version, global terminators) still fail.
pub fn compile_config_lenient(config: &Config) -> Result<LenientCompile, Vec<Diagnostic>> {
    let errors = config_errors(config);
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut rules = vec![];
    let mut skipped_rule_ids = vec![];
    let mut diagnostics = vec![];
    let mut ids = BTreeSet::new();
    let positions = config.rule_positions();
    for (order, (rule, position)) in config.rules.iter().zip(positions).enumerate() {
        match compile_rule(rule, order, position, &mut ids) {
            Ok(Some(compiled)) => rules.push(compiled),
            Ok(None) => {}
            Err(rule_errors) => {
                if rule.enabled {
                    skipped_rule_ids.push(rule.id.clone());
                }
                diagnostics.extend(rule_errors);
            }
        }
    }
    let regex_set = build_regex_set(&mut rules);
    Ok(LenientCompile {
        compiled: CompiledConfig {
            config: config.clone(),
            rules,
            regex_set,
        },
        skipped_rule_ids,
        diagnostics,
    })
}

fn build_regex_set(rules: &mut [CompiledRule]) -> Option<(RegexSet, Vec<usize>)> {
    let mut patterns = Vec::new();
    let mut indices = Vec::new();
    for (idx, compiled) in rules.iter_mut().enumerate() {
        if compiled.rule.match_spec.kind == MatchKind::Regex {
            let pattern = if compiled.rule.ignore_case {
                format!("(?i:(?:{}))$", compiled.rule.match_spec.value)
            } else {
                format!("(?:{})$", compiled.rule.match_spec.value)
            };
            compiled.regex_set_slot = Some(patterns.len());
            patterns.push(pattern);
            indices.push(idx);
        }
    }
    if patterns.is_empty() {
        return None;
    }
    let size_limit = 1_048_576usize.saturating_mul(patterns.len());
    match RegexSetBuilder::new(&patterns)
        .size_limit(size_limit)
        .build()
    {
        Ok(set) => Some((set, indices)),
        Err(_) => {
            for compiled in rules.iter_mut() {
                compiled.regex_set_slot = None;
            }
            None
        }
    }
}
/// Whether `rule` would be among the compiled rules when it is the first with its ID:
/// enabled, with a nonempty ID, and compiling on its own.
pub(crate) fn rule_compiles(rule: &Rule) -> bool {
    matches!(compile_rule(rule, 0, 0, &mut BTreeSet::new()), Ok(Some(_)))
}
/// Errors that concern the whole configuration rather than one rule.
fn config_errors(config: &Config) -> Vec<Diagnostic> {
    let mut errors = vec![];
    if !(1..=SUPPORTED_SCHEMA_VERSION).contains(&config.version) {
        // B-43: a newer schema has its own code so hosts can open it read-only.
        errors.push(if config.version > SUPPORTED_SCHEMA_VERSION {
            diag(
                diagnostic_code::SCHEMA_NEWER,
                "Configuration was written by a newer release",
                "version",
            )
        } else {
            diag(
                diagnostic_code::SCHEMA_VERSION,
                "Unsupported configuration version",
                "version",
            )
        });
    }
    if config.globals.terminators.iter().any(|t| t.is_empty()) {
        errors.push(diag(
            "terminator",
            "Empty terminator is invalid",
            "globals.terminators",
        ));
    }
    errors
}
/// Compiles one rule; `Ok(None)` for a disabled rule, of which only the ID is checked.
/// `order` is the rule's index in `Config::rules`; `position` its index in the serialized
/// `rules` array (which also holds unreadable entries), used in diagnostic paths.
fn compile_rule(
    rule: &Rule,
    order: usize,
    position: usize,
    ids: &mut BTreeSet<String>,
) -> Result<Option<CompiledRule>, Vec<Diagnostic>> {
    let base = format!("rules[{position}]");
    let mut errors = vec![];
    if rule.id.trim().is_empty() || !ids.insert(rule.id.clone()) {
        errors.push(diag(
            "rule_id",
            "Rule ID must be nonempty and unique",
            &format!("{base}.id"),
        ));
    }
    if !rule.enabled {
        return if errors.is_empty() {
            Ok(None)
        } else {
            Err(errors)
        };
    }
    if rule.match_spec.value.is_empty() {
        errors.push(diag(
            "match_empty",
            "Trigger must not be empty",
            &format!("{base}.match.value"),
        ));
        return Err(errors);
    }
    if rule.match_spec.value.len() > 8192 {
        errors.push(diag(
            "match_limit",
            "Trigger exceeds 8192 bytes",
            &format!("{base}.match.value"),
        ));
        return Err(errors);
    }
    if rule.trigger_mode == TriggerMode::Immediate && rule.match_spec.kind == MatchKind::Regex {
        errors.push(diag(
            "immediate_regex",
            "Immediate mode requires a literal trigger",
            &format!("{base}.trigger_mode"),
        ));
    }
    if rule
        .terminator
        .as_ref()
        .is_some_and(|t| t.keys.is_empty() || t.keys.iter().any(String::is_empty))
    {
        errors.push(diag(
            "terminator",
            "Override requires nonempty terminators; use null to inherit",
            &format!("{base}.terminator"),
        ));
    }
    let (regex, literal, lower_literal, captures_len) = match rule.match_spec.kind {
        MatchKind::Literal => {
            let lower = if rule.ignore_case {
                Some(rule.match_spec.value.to_lowercase())
            } else {
                None
            };
            (
                None,
                Some(CompiledLiteral::new(
                    rule.match_spec.value.clone(),
                    rule.ignore_case,
                )),
                lower,
                1,
            )
        }
        MatchKind::Regex => {
            let pattern = format!("(?:{})$", rule.match_spec.value);
            let re = match RegexBuilder::new(&pattern)
                .case_insensitive(rule.ignore_case)
                .size_limit(1_048_576)
                .build()
            {
                Ok(re) => re,
                Err(_) => {
                    errors.push(diag(
                        "regex_unsupported",
                        "Invalid/unsupported Rust regex; .NET lookaround and backreferences need rewriting",
                        &format!("{base}.match.value"),
                    ));
                    return Err(errors);
                }
            };
            if re.is_match("") {
                errors.push(diag(
                    "empty_match",
                    "Regex must not match an empty input",
                    &format!("{base}.match.value"),
                ));
            }
            let captures_len = re.captures_len();
            (Some(re), None, None, captures_len)
        }
    };
    match &rule.parameter {
        ParameterSource::FirstCapture if captures_len < 2 => errors.push(diag(
            "capture_missing",
            "First capture requires regex group 1",
            &format!("{base}.parameter"),
        )),
        ParameterSource::CaptureTemplate { template } => match capture_indices(template) {
            Ok(indices) => {
                if indices.iter().any(|i| *i >= captures_len) {
                    errors.push(diag(
                        "capture_missing",
                        "Template references a nonexistent capture",
                        &format!("{base}.parameter"),
                    ));
                }
            }
            Err(m) => errors.push(diag("capture_template", m, &format!("{base}.parameter"))),
        },
        _ => {}
    }
    for mut d in validate_action(&rule.action) {
        d.path = format!(
            "{base}.action{}",
            if d.path.is_empty() {
                String::new()
            } else {
                format!(".{}", d.path)
            }
        );
        errors.push(d);
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(Some(CompiledRule {
        rule: rule.clone(),
        regex,
        literal,
        lower_literal,
        regex_set_slot: None,
        order,
    }))
}
pub fn validate_action(action: &Action) -> Vec<Diagnostic> {
    let mut errors = vec![];
    if let Action::SendKeys {
        syntax_variables, ..
    } = action
    {
        errors.extend(validate_syntax_variables(syntax_variables));
    }
    match action {
        Action::SendKeys {
            source: ContentSource::Inline { value },
            ..
        } => {
            let mut dummy = VariableContext {
                clipboard: Some(String::new()),
                selection: Some(String::new()),
                ..VariableContext::default()
            };
            let mut rest = value.as_str();
            while let Some(start) = rest.find("{param:") {
                let after = &rest[start + 7..];
                let Some(end) = after.find('}') else {
                    break;
                };
                dummy.parameters.insert(
                    after[..end].into(),
                    serde_json::Value::String(String::new()),
                );
                rest = &after[end + 1..];
            }
            if let Err(mut e) =
                render_template(value, &dummy, true).and_then(|v| parse_sendkeys(&v))
            {
                errors.append(&mut e);
            }
        }
        Action::Steps { plan } => errors.extend(validate_plan(plan)),
        Action::Replay { plan, speed } => {
            errors.extend(validate_plan(plan));
            if let Err(mut e) = scale_replay(plan, *speed) {
                errors.append(&mut e);
            }
        }
        Action::Hotkey { keys } => validate_keys(keys, &mut errors, SourceSpan::default()),
        Action::Open {
            target,
            args,
            working_directory,
        } => validate_open(target, args, working_directory.as_deref(), &mut errors),
        Action::Text {
            source: ContentSource::File { path, .. },
            ..
        }
        | Action::SendKeys {
            source: ContentSource::File { path, .. },
            ..
        } => {
            if path.is_empty() || path.contains('\0') {
                errors.push(diag(
                    "file_path",
                    "File path must be nonempty and contain no NUL",
                    "source.path",
                ));
            }
        }
        Action::Reusable { action_id, .. } | Action::Quicker { action_id, .. } => {
            if action_id.trim().is_empty() {
                errors.push(diag("action_id", "Action ID is required", "action_id"));
            }
        }
        Action::Common { function } => {
            if function.trim().is_empty() {
                errors.push(diag(
                    "common_function",
                    "Common function is required",
                    "function",
                ));
            }
        }
        Action::Image { asset, name } => {
            if !is_asset_name(asset) {
                errors.push(diag(
                    IMAGE_ASSET,
                    "Image asset must be <sha256>.<png|jpg|gif|bmp|webp>",
                    "asset",
                ));
            }
            if name.chars().count() > MAX_ASSET_DISPLAY_NAME_CHARS {
                errors.push(diag(
                    IMAGE_NAME,
                    "Image name exceeds 200 characters",
                    "name",
                ));
            }
        }
        _ => {}
    }
    errors
}
fn validate_keys(keys: &[Key], errors: &mut Vec<Diagnostic>, span: SourceSpan) {
    if keys.is_empty() || keys.len() > 8 {
        errors.push(Diagnostic::error(
            "hotkey",
            "Shortcut requires 1..8 keys",
            span.clone(),
        ));
    }
    let mut seen = BTreeSet::new();
    for key in keys {
        if !seen.insert(canonical_key(key)) {
            errors.push(Diagnostic::error(
                "key_duplicate",
                "Duplicate shortcut key",
                span.clone(),
            ));
        }
        validate_key(key, errors, span.clone());
    }
}
fn validate_key(key: &Key, errors: &mut Vec<Diagnostic>, span: SourceSpan) {
    match key {
        Key::Named { name } => {
            if let Err(m) = parse_key(name) {
                errors.push(Diagnostic::error("key", m, span));
            }
        }
        Key::WindowsCode { code } => {
            if !(1..=255).contains(code) {
                errors.push(Diagnostic::error(
                    "key_code",
                    "Windows key code outside 1..255",
                    span,
                ));
            }
        }
        Key::PlatformPrimary => {}
    }
}
fn validate_open(
    target: &str,
    args: &[String],
    directory: Option<&str>,
    errors: &mut Vec<Diagnostic>,
) {
    if target.trim().is_empty()
        || target.contains('\0')
        || args.iter().any(|s| s.contains('\0'))
        || directory.is_some_and(|s| s.contains('\0'))
    {
        errors.push(diag(
            "open_target",
            "Open target/arguments must be valid and contain no NUL",
            "target",
        ));
    }
}
pub fn validate_plan(plan: &ActionPlan) -> Vec<Diagnostic> {
    let mut errors = vec![];
    let mut keys = BTreeSet::new();
    let mut buttons = BTreeSet::new();
    if plan.version != SCHEMA_VERSION {
        errors.push(diag(
            "plan_version",
            "Unsupported action plan version",
            "version",
        ));
    }
    if plan.steps.len() > MAX_STEPS {
        errors.push(diag(
            "step_limit",
            "Action plan exceeds 10000 steps",
            "steps",
        ));
    }
    for (index, step) in plan.steps.iter().enumerate() {
        let mut local = vec![];
        let span = step.span.clone();
        if let TargetPolicy::Declared { process } = &step.target {
            if process.trim().is_empty() {
                local.push(Diagnostic::error(
                    "target",
                    "Declared target must name a process/bundle",
                    span.clone(),
                ));
            }
        }
        match &step.operation {
            Operation::KeyDown { key } => {
                validate_key(key, &mut local, span.clone());
                if !keys.insert(canonical_key(key)) {
                    local.push(Diagnostic::error(
                        "key_pair",
                        "Key is already held by this plan",
                        span.clone(),
                    ));
                }
            }
            Operation::KeyUp { key } => {
                validate_key(key, &mut local, span.clone());
                if !keys.remove(&canonical_key(key)) {
                    local.push(Diagnostic::error(
                        "key_pair",
                        "Key release has no preceding press",
                        span.clone(),
                    ));
                }
            }
            Operation::KeyPress { key } => validate_key(key, &mut local, span.clone()),
            Operation::Hotkey { keys } => validate_keys(keys, &mut local, span.clone()),
            Operation::MouseButton { button, state } => {
                let name = format!("{button:?}");
                match state {
                    ButtonState::Down => {
                        if !buttons.insert(name) {
                            local.push(Diagnostic::error(
                                "button_pair",
                                "Mouse button is already held",
                                span.clone(),
                            ));
                        }
                    }
                    ButtonState::Up => {
                        if !buttons.remove(&name) {
                            local.push(Diagnostic::error(
                                "button_pair",
                                "Mouse release has no preceding press",
                                span.clone(),
                            ));
                        }
                    }
                    _ => {}
                }
            }
            Operation::Delay { ms } => {
                if *ms > MAX_DELAY_MS {
                    local.push(Diagnostic::error(
                        "delay_limit",
                        "Delay exceeds one hour",
                        span.clone(),
                    ));
                }
            }
            Operation::MouseMove {
                x,
                y,
                relative,
                percent,
            } => {
                if !x.is_finite()
                    || !y.is_finite()
                    || (*percent
                        && (*relative || !(0.0..=100.0).contains(x) || !(0.0..=100.0).contains(y)))
                {
                    local.push(Diagnostic::error(
                        "coordinate",
                        "Coordinates must be finite; percentages are absolute 0..100",
                        span.clone(),
                    ));
                }
            }
            Operation::PasteFiles { paths } => {
                if paths.is_empty() || paths.iter().any(|s| s.is_empty() || s.contains('\0')) {
                    local.push(Diagnostic::error(
                        "file_path",
                        "File list requires nonempty valid paths",
                        span.clone(),
                    ));
                }
            }
            Operation::PasteImage { path } => {
                if path.is_empty() || path.contains('\0') {
                    local.push(Diagnostic::error(
                        "image_path",
                        "Image path is invalid",
                        span.clone(),
                    ));
                }
            }
            Operation::Open {
                target,
                args,
                working_directory,
            } => validate_open(target, args, working_directory.as_deref(), &mut local),
            _ => {}
        }
        for mut d in local {
            d.path = format!("steps[{index}].{}", d.path);
            errors.push(d);
        }
    }
    if !keys.is_empty() {
        errors.push(diag("key_pair", "Plan ends with held keys", "steps"));
    }
    if !buttons.is_empty() {
        errors.push(diag(
            "button_pair",
            "Plan ends with held mouse buttons",
            "steps",
        ));
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn literal_rule(id: &str, value: &str, ignore_case: bool) -> Rule {
        Rule {
            id: id.into(),
            enabled: true,
            ignore_case,
            trigger_mode: TriggerMode::Terminator,
            match_spec: MatchSpec {
                kind: MatchKind::Literal,
                value: value.into(),
            },
            action: Action::Text {
                method: OutputMethod::default(),
                source: ContentSource::Inline {
                    value: "out".into(),
                },
            },
            ..Rule::default()
        }
    }

    fn regex_rule(id: &str, value: &str, ignore_case: bool) -> Rule {
        Rule {
            id: id.into(),
            enabled: true,
            ignore_case,
            trigger_mode: TriggerMode::Terminator,
            match_spec: MatchSpec {
                kind: MatchKind::Regex,
                value: value.into(),
            },
            parameter: ParameterSource::FirstCapture,
            action: Action::Text {
                method: OutputMethod::default(),
                source: ContentSource::Inline {
                    value: "out".into(),
                },
            },
            ..Rule::default()
        }
    }

    fn fg() -> ForegroundContext {
        ForegroundContext {
            platform: Platform::Windows,
            process: "notepad.exe".into(),
            bundle_id: String::new(),
        }
    }

    #[test]
    fn literal_case_sensitive_and_word_boundary() {
        let compiled = compile_config(&Config {
            rules: vec![literal_rule("r1", "sig", false)],
            ..Config::default()
        })
        .unwrap();

        let hit = compiled
            .match_input("hello sig", Some("space"), &fg())
            .unwrap();
        assert_eq!(hit.rule_id, "r1");
        assert_eq!(hit.matched, "sig");
        assert_eq!(hit.erase_chars, 3);
        assert_eq!(hit.captures, vec![Some("sig".into())]);

        assert!(compiled
            .match_input("hello SIG", Some("space"), &fg())
            .is_none());
        assert!(compiled
            .match_input("hellosig", Some("space"), &fg())
            .is_none());
    }

    #[test]
    fn literal_ignore_case_unicode_multichar_folding_and_boundary() {
        // 'İ' (\u{0130}) folds to ['i', '\u{0307}'] (2 chars); 'i\u{0307}' is 2 chars.
        let compiled = compile_config(&Config {
            rules: vec![
                literal_rule("dotted", "i\u{0307}", true),
                literal_rule("combining_only", "\u{0307}", true),
            ],
            ..Config::default()
        })
        .unwrap();

        let hit = compiled
            .match_input("hi \u{0130}", Some("space"), &fg())
            .unwrap();
        assert_eq!(hit.rule_id, "dotted");
        assert_eq!(hit.matched, "\u{0130}");
        assert_eq!(hit.erase_chars, 1);
        assert_eq!(hit.captures, vec![Some("\u{0130}".into())]);

        // '\u{0307}' must not match the trailing half of '\u{0130}'!
        let partial_only = compile_config(&Config {
            rules: vec![literal_rule("combining_only", "\u{0307}", true)],
            ..Config::default()
        })
        .unwrap();
        assert!(partial_only
            .match_input("hi \u{0130}", Some("space"), &fg())
            .is_none());

        // Reverse direction: rule is '\u{0130}' (1 char), input has "i\u{0307}" (2 chars).
        let reverse = compile_config(&Config {
            rules: vec![literal_rule("cap_i_dot", "\u{0130}", true)],
            ..Config::default()
        })
        .unwrap();
        let hit2 = reverse
            .match_input("hi i\u{0307}", Some("space"), &fg())
            .unwrap();
        assert_eq!(hit2.matched, "i\u{0307}");
        assert_eq!(hit2.erase_chars, 2);
        assert_eq!(hit2.captures, vec![Some("i\u{0307}".into())]);
    }

    #[test]
    fn regex_set_preserves_mixed_case_sensitivity_captures_and_s17_ties() {
        let compiled = compile_config(&Config {
            rules: vec![
                regex_rule("re_ci", r"id-(\d+)", true),
                regex_rule("re_cs", r"ID-(\d+)", false),
                literal_rule("lit1", "abc", true),
                literal_rule("lit2", "ABC", false),
            ],
            ..Config::default()
        })
        .unwrap();

        let hit_ci = compiled.match_input("ID-42", Some("space"), &fg()).unwrap();
        assert_eq!(hit_ci.rule_id, "re_ci");
        assert_eq!(hit_ci.parameter.as_deref(), Some("42"));
        assert_eq!(hit_ci.tied_rule_ids, vec!["re_cs".to_string()]);

        let hit_ci_lower = compiled.match_input("id-7", Some("space"), &fg()).unwrap();
        assert_eq!(hit_ci_lower.rule_id, "re_ci");
        assert!(hit_ci_lower.tied_rule_ids.is_empty());

        let hit_lit = compiled.match_input("ABC", Some("space"), &fg()).unwrap();
        assert_eq!(hit_lit.rule_id, "lit1");
        assert_eq!(hit_lit.tied_rule_ids, vec!["lit2".to_string()]);
    }

    #[test]
    fn regex_set_survives_rule_index_shift_after_cloud_override() {
        let personal = compile_config(&Config {
            rules: vec![
                literal_rule("p1", "override-me", false),
                regex_rule("re1", r"num-(\d+)", false),
            ],
            ..Config::default()
        })
        .unwrap();

        let cloud = CloudTable {
            schema_version: 1,
            revision: 1,
            updated_at: None,
            rules: vec![literal_rule("c1", "override-me", false)],
            unreadable_count: 0,
        };

        let merged = merge_cloud(
            &personal,
            Some(&cloud),
            true,
            &BTreeSet::new(),
            &[],
            &|_| true,
        );
        let hit = merged
            .compiled
            .match_input("num-99", Some("space"), &fg())
            .unwrap();
        assert_eq!(hit.rule_id, "re1");
        assert_eq!(hit.parameter.as_deref(), Some("99"));
    }
}
