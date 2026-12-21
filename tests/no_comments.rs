use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

const SKIPPED_DIRS: &[&str] = &[
    ".git",
    "target",
    "dist",
    ".audit",
    ".claude",
    "node_modules",
    "DerivedData",
    ".build",
    ".wrangler",
];
const MAX_SHEBANG_BYTES: u64 = 256;
const MAX_SNIPPET_CHARS: usize = 120;
const FIX_GUIDANCE: &str = "Delete this comment and express intent through names, types, or tests. Allowed exceptions: SPDX-License-Identifier: <id>, EXTERNAL(<source>): <reason>, or ISSUE(<url-or-rfc>): <reason>. For required Rust lint suppressions, use #[expect(lint, reason = \"...\")].";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceKind {
    Rust,
    C,
    Swift,
    JsTs,
    Sql,
    Shell,
    Python,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommentStyle {
    Line,
    DocLine,
    Block,
    DocBlock,
    Hash,
    SqlLine,
}

impl CommentStyle {
    fn label(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::DocLine => "doc-line",
            Self::Block => "block",
            Self::DocBlock => "doc-block",
            Self::Hash => "hash",
            Self::SqlLine => "sql-line",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CommentSpan {
    style: CommentStyle,
    line: usize,
    column: usize,
    raw: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AllowedException {
    SpdxLicense,
    ExternalConstraint,
    IssueReference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViolationReason {
    DocCommentDisallowed,
    MultiLineCommentDisallowed,
    MalformedExternalTag,
    MalformedIssueTag,
    DisallowedComment,
}

impl ViolationReason {
    fn message(self) -> &'static str {
        match self {
            Self::DocCommentDisallowed => "doc comments are disallowed in this repository",
            Self::MultiLineCommentDisallowed => "multi-line block comments are disallowed",
            Self::MalformedExternalTag => "expected EXTERNAL(<source>): <reason>",
            Self::MalformedIssueTag => "expected ISSUE(<https://...|RFC ...|#digits>): <reason>",
            Self::DisallowedComment => "disallowed comment",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Violation {
    path: PathBuf,
    span: CommentSpan,
    reason: ViolationReason,
}

struct Cursor<'a> {
    source: &'a str,
    pos: usize,
    line: usize,
    column: usize,
}

impl<'a> Cursor<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            pos: 0,
            line: 1,
            column: 1,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.source.len()
    }

    fn rest(&self) -> &'a str {
        &self.source[self.pos..]
    }

    fn peek_char(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn prev_char(&self) -> Option<char> {
        self.source[..self.pos].chars().next_back()
    }

    fn bump_char(&mut self) -> Option<char> {
        let ch = self.peek_char()?;
        self.pos += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(ch)
    }

    fn bump_chars(&mut self, count: usize) {
        for _ in 0..count {
            if self.bump_char().is_none() {
                break;
            }
        }
    }

    fn consume_to_line_end(&mut self) {
        while let Some(ch) = self.peek_char() {
            if ch == '\n' {
                break;
            }
            self.bump_char();
        }
    }

    fn slice_from(&self, start: usize) -> &'a str {
        &self.source[start..self.pos]
    }
}

fn is_ident_continue(ch: char) -> bool {
    ch == '_' || ch.is_alphanumeric()
}

fn classify_extension(path: &Path) -> Option<SourceKind> {
    match path.extension()?.to_str()? {
        "rs" => Some(SourceKind::Rust),
        "c" | "h" => Some(SourceKind::C),
        "swift" => Some(SourceKind::Swift),
        "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "mts" | "cts" => Some(SourceKind::JsTs),
        "sql" => Some(SourceKind::Sql),
        "sh" => Some(SourceKind::Shell),
        "py" => Some(SourceKind::Python),
        _ => None,
    }
}

fn classify_shebang(first_line: &str) -> Option<SourceKind> {
    let shebang = first_line.strip_prefix("#!")?;
    if shebang.contains("python") {
        Some(SourceKind::Python)
    } else if shebang.contains("bash") || shebang.contains("sh") {
        Some(SourceKind::Shell)
    } else if shebang.contains("node") || shebang.contains("deno") || shebang.contains("bun") {
        Some(SourceKind::JsTs)
    } else if shebang.contains("swift") {
        Some(SourceKind::Swift)
    } else {
        None
    }
}

fn classify_file(path: &Path) -> io::Result<Option<SourceKind>> {
    if path.extension().is_some() {
        return Ok(classify_extension(path));
    }
    let file = File::open(path)?;
    let mut reader = BufReader::new(file.take(MAX_SHEBANG_BYTES));
    let mut first_line = Vec::new();
    reader.read_until(b'\n', &mut first_line)?;
    let Ok(line) = std::str::from_utf8(&first_line) else {
        return Ok(None);
    };
    Ok(classify_shebang(line.trim_end_matches(['\r', '\n'])))
}

fn collect_source_files(root: &Path) -> io::Result<Vec<(PathBuf, SourceKind)>> {
    let mut files = Vec::new();
    collect_source_files_rec(root, &mut files)?;
    Ok(files)
}

fn collect_source_files_rec(dir: &Path, out: &mut Vec<(PathBuf, SourceKind)>) -> io::Result<()> {
    let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|dir_name| SKIPPED_DIRS.contains(&dir_name))
            {
                continue;
            }
            collect_source_files_rec(&path, out)?;
        } else if file_type.is_file()
            && let Some(kind) = classify_file(&path)?
        {
            out.push((path, kind));
        }
    }
    Ok(())
}

fn rust_raw_string_prefix(rest: &str, prev_char: Option<char>) -> Option<(usize, usize)> {
    if prev_char.is_some_and(is_ident_continue) {
        return None;
    }
    let prefix_len = if rest.starts_with("br") || rest.starts_with("cr") {
        2
    } else if rest.starts_with('r') {
        1
    } else {
        return None;
    };
    let bytes = &rest.as_bytes()[prefix_len..];
    let hashes = bytes.iter().take_while(|&&b| b == b'#').count();
    if bytes.get(hashes) == Some(&b'"') {
        Some((prefix_len, hashes))
    } else {
        None
    }
}

fn skip_rust_raw_string(cursor: &mut Cursor<'_>, prefix_len: usize, hashes: usize) {
    cursor.bump_chars(prefix_len + hashes + 1);
    while let Some(ch) = cursor.bump_char() {
        if ch == '"' && cursor.rest().len() >= hashes {
            let matches_hashes = cursor.rest().as_bytes()[..hashes]
                .iter()
                .all(|&b| b == b'#');
            if matches_hashes {
                cursor.bump_chars(hashes);
                return;
            }
        }
    }
}

fn skip_quoted_with_escapes(cursor: &mut Cursor<'_>, quote: char, stop_on_newline: bool) {
    cursor.bump_char();
    while let Some(ch) = cursor.bump_char() {
        if ch == '\\' {
            cursor.bump_char();
        } else if ch == quote || (stop_on_newline && ch == '\n') {
            return;
        }
    }
}

fn skip_rust_char_or_lifetime(cursor: &mut Cursor<'_>) {
    let mut chars = cursor.rest().chars();
    let Some('\'') = chars.next() else {
        return;
    };
    let Some(first) = chars.next() else {
        cursor.bump_char();
        return;
    };
    if first == '\\' {
        cursor.bump_chars(2);
        cursor.bump_char();
        while let Some(ch) = cursor.bump_char() {
            if ch == '\'' || ch == '\n' {
                return;
            }
        }
        return;
    }
    if first != '\'' && first != '\n' && first != '\r' && chars.next() == Some('\'') {
        cursor.bump_chars(3);
        return;
    }
    cursor.bump_char();
    while cursor.peek_char().is_some_and(is_ident_continue) {
        cursor.bump_char();
    }
}

fn scan_rust(source: &str) -> Vec<CommentSpan> {
    let mut cursor = Cursor::new(source);
    let mut comments = Vec::new();
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if let Some((prefix_len, hashes)) = rust_raw_string_prefix(rest, cursor.prev_char()) {
            skip_rust_raw_string(&mut cursor, prefix_len, hashes);
            continue;
        }
        if rest.starts_with('"') {
            skip_quoted_with_escapes(&mut cursor, '"', false);
            continue;
        }
        if rest.starts_with('\'') {
            skip_rust_char_or_lifetime(&mut cursor);
            continue;
        }
        if rest.starts_with("//") {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.consume_to_line_end();
            let raw = cursor.slice_from(start).trim_end_matches('\r');
            let style =
                if raw.starts_with("//!") || (raw.starts_with("///") && !raw.starts_with("////")) {
                    CommentStyle::DocLine
                } else {
                    CommentStyle::Line
                };
            comments.push(CommentSpan {
                style,
                line,
                column,
                raw: raw.to_owned(),
            });
            continue;
        }
        if rest.starts_with("/*") {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.bump_chars(2);
            let mut depth = 1usize;
            while depth > 0 && !cursor.is_eof() {
                if cursor.rest().starts_with("/*") {
                    cursor.bump_chars(2);
                    depth += 1;
                } else if cursor.rest().starts_with("*/") {
                    cursor.bump_chars(2);
                    depth -= 1;
                } else {
                    cursor.bump_char();
                }
            }
            let raw = cursor.slice_from(start);
            let style = if raw.starts_with("/*!")
                || (raw.starts_with("/**") && !raw.starts_with("/***") && raw != "/**/")
            {
                CommentStyle::DocBlock
            } else {
                CommentStyle::Block
            };
            comments.push(CommentSpan {
                style,
                line,
                column,
                raw: raw.to_owned(),
            });
            continue;
        }
        cursor.bump_char();
    }
    comments
}

fn scan_c(source: &str) -> Vec<CommentSpan> {
    let mut cursor = Cursor::new(source);
    let mut comments = Vec::new();
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if rest.starts_with('"') {
            skip_quoted_with_escapes(&mut cursor, '"', false);
            continue;
        }
        if rest.starts_with('\'') {
            skip_quoted_with_escapes(&mut cursor, '\'', true);
            continue;
        }
        if rest.starts_with("//") {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.consume_to_line_end();
            let raw = cursor.slice_from(start).trim_end_matches('\r');
            comments.push(CommentSpan {
                style: CommentStyle::Line,
                line,
                column,
                raw: raw.to_owned(),
            });
            continue;
        }
        if rest.starts_with("/*") {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.bump_chars(2);
            while !cursor.is_eof() {
                if cursor.rest().starts_with("*/") {
                    cursor.bump_chars(2);
                    break;
                }
                cursor.bump_char();
            }
            comments.push(CommentSpan {
                style: CommentStyle::Block,
                line,
                column,
                raw: cursor.slice_from(start).to_owned(),
            });
            continue;
        }
        cursor.bump_char();
    }
    comments
}

struct PendingHeredoc {
    delimiter: String,
    strip_leading_tabs: bool,
}

fn is_shell_comment_delimiter(ch: char) -> bool {
    matches!(ch, ' ' | '\t' | ';' | '(' | ')' | '&' | '|' | '{' | '}')
}

fn is_heredoc_word_boundary(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '\t' | '\n' | '\r' | ';' | '&' | '|' | '(' | ')' | '<' | '>'
    )
}

fn skip_shell_single_quoted(cursor: &mut Cursor<'_>) {
    cursor.bump_char();
    while let Some(ch) = cursor.bump_char() {
        if ch == '\'' {
            return;
        }
    }
}

fn skip_shell_param_expansion(
    cursor: &mut Cursor<'_>,
    comments: &mut Vec<CommentSpan>,
    pending_heredocs: &mut VecDeque<PendingHeredoc>,
) {
    cursor.bump_chars(2);
    let mut depth = 1usize;
    while depth > 0 && !cursor.is_eof() {
        let rest = cursor.rest();
        if rest.starts_with('\\') {
            cursor.bump_char();
            cursor.bump_char();
        } else if rest.starts_with('\'') {
            skip_shell_single_quoted(cursor);
        } else if rest.starts_with('"') {
            skip_shell_double_quoted(cursor, comments, pending_heredocs);
        } else if rest.starts_with('{') {
            cursor.bump_char();
            depth += 1;
        } else if rest.starts_with('}') {
            cursor.bump_char();
            depth -= 1;
        } else {
            cursor.bump_char();
        }
    }
}

fn skip_shell_double_quoted(
    cursor: &mut Cursor<'_>,
    comments: &mut Vec<CommentSpan>,
    pending_heredocs: &mut VecDeque<PendingHeredoc>,
) {
    cursor.bump_char();
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if rest.starts_with('\\') {
            cursor.bump_char();
            cursor.bump_char();
        } else if rest.starts_with('"') {
            cursor.bump_char();
            return;
        } else if rest.starts_with("${") {
            skip_shell_param_expansion(cursor, comments, pending_heredocs);
        } else if rest.starts_with("$(") {
            cursor.bump_chars(2);
            scan_shell_segment(cursor, true, comments, pending_heredocs);
        } else {
            cursor.bump_char();
        }
    }
}

fn parse_shell_heredoc(cursor: &mut Cursor<'_>) -> Option<PendingHeredoc> {
    cursor.bump_chars(2);
    let strip_leading_tabs = if cursor.peek_char() == Some('-') {
        cursor.bump_char();
        true
    } else {
        false
    };
    while matches!(cursor.peek_char(), Some(' ' | '\t')) {
        cursor.bump_char();
    }
    let mut delimiter = String::new();
    while let Some(ch) = cursor.peek_char() {
        if is_heredoc_word_boundary(ch) {
            break;
        }
        match ch {
            '\'' => {
                cursor.bump_char();
                while let Some(inner) = cursor.bump_char() {
                    if inner == '\'' {
                        break;
                    }
                    delimiter.push(inner);
                }
            }
            '"' => {
                cursor.bump_char();
                while let Some(inner) = cursor.bump_char() {
                    if inner == '"' {
                        break;
                    }
                    if inner == '\\'
                        && let Some(escaped) = cursor.bump_char()
                    {
                        delimiter.push(escaped);
                        continue;
                    }
                    delimiter.push(inner);
                }
            }
            '\\' => {
                cursor.bump_char();
                if let Some(escaped) = cursor.bump_char() {
                    delimiter.push(escaped);
                }
            }
            other => {
                cursor.bump_char();
                delimiter.push(other);
            }
        }
    }
    if delimiter.is_empty() {
        None
    } else {
        Some(PendingHeredoc {
            delimiter,
            strip_leading_tabs,
        })
    }
}

fn drain_shell_heredocs(cursor: &mut Cursor<'_>, pending_heredocs: &mut VecDeque<PendingHeredoc>) {
    while let Some(heredoc) = pending_heredocs.pop_front() {
        while !cursor.is_eof() {
            let line_start = cursor.pos;
            cursor.consume_to_line_end();
            let raw_line = cursor.slice_from(line_start).trim_end_matches('\r');
            if cursor.peek_char() == Some('\n') {
                cursor.bump_char();
            }
            let candidate = if heredoc.strip_leading_tabs {
                raw_line.trim_start_matches('\t')
            } else {
                raw_line
            };
            if candidate == heredoc.delimiter {
                break;
            }
        }
    }
}

fn scan_shell_segment(
    cursor: &mut Cursor<'_>,
    stop_at_rparen: bool,
    comments: &mut Vec<CommentSpan>,
    pending_heredocs: &mut VecDeque<PendingHeredoc>,
) {
    let mut at_token_start = true;
    let mut nested_parens = 0usize;
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if rest.starts_with('\n') {
            cursor.bump_char();
            drain_shell_heredocs(cursor, pending_heredocs);
            at_token_start = true;
            continue;
        }
        if rest.starts_with('\\') {
            cursor.bump_char();
            if cursor.bump_char() != Some('\n') {
                at_token_start = false;
            }
            continue;
        }
        if rest.starts_with('\'') {
            skip_shell_single_quoted(cursor);
            at_token_start = false;
            continue;
        }
        if rest.starts_with('"') {
            skip_shell_double_quoted(cursor, comments, pending_heredocs);
            at_token_start = false;
            continue;
        }
        if rest.starts_with("$#") {
            cursor.bump_chars(2);
            at_token_start = false;
            continue;
        }
        if rest.starts_with("${") {
            skip_shell_param_expansion(cursor, comments, pending_heredocs);
            at_token_start = false;
            continue;
        }
        if rest.starts_with("$(") {
            cursor.bump_chars(2);
            scan_shell_segment(cursor, true, comments, pending_heredocs);
            at_token_start = false;
            continue;
        }
        if rest.starts_with("<<<") {
            cursor.bump_chars(3);
            at_token_start = false;
            continue;
        }
        if rest.starts_with("<<") {
            if let Some(heredoc) = parse_shell_heredoc(cursor) {
                pending_heredocs.push_back(heredoc);
            }
            at_token_start = false;
            continue;
        }
        if rest.starts_with('#') && at_token_start {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.consume_to_line_end();
            let raw = cursor.slice_from(start).trim_end_matches('\r');
            comments.push(CommentSpan {
                style: CommentStyle::Hash,
                line,
                column,
                raw: raw.to_owned(),
            });
            continue;
        }
        if let Some(ch) = cursor.bump_char() {
            if stop_at_rparen {
                if ch == '(' {
                    nested_parens += 1;
                } else if ch == ')' {
                    if nested_parens == 0 {
                        return;
                    }
                    nested_parens -= 1;
                }
            }
            at_token_start = is_shell_comment_delimiter(ch);
        }
    }
}

fn scan_shell(source: &str) -> Vec<CommentSpan> {
    let mut cursor = Cursor::new(source);
    let mut comments = Vec::new();
    let mut pending_heredocs = VecDeque::new();
    if cursor.rest().starts_with("#!") {
        cursor.consume_to_line_end();
        if cursor.peek_char() == Some('\n') {
            cursor.bump_char();
        }
    }
    scan_shell_segment(&mut cursor, false, &mut comments, &mut pending_heredocs);
    comments
}

fn python_string_prefix(rest: &str, prev_char: Option<char>) -> Option<(usize, bool)> {
    let bytes = rest.as_bytes();
    let prev_is_ident = prev_char.is_some_and(is_ident_continue);
    for prefix_len in [2usize, 1, 0] {
        if prefix_len > 0 && prev_is_ident {
            continue;
        }
        if bytes.len() <= prefix_len {
            continue;
        }
        let quote = bytes[prefix_len];
        if quote != b'\'' && quote != b'"' {
            continue;
        }
        let prefix = &rest[..prefix_len];
        let valid = match prefix_len {
            0 => true,
            1 => matches!(
                prefix.as_bytes()[0].to_ascii_lowercase(),
                b'r' | b'u' | b'b' | b'f' | b't'
            ),
            2 => {
                let first = prefix.as_bytes()[0].to_ascii_lowercase();
                let second = prefix.as_bytes()[1].to_ascii_lowercase();
                matches!(
                    (first, second),
                    (b'r', b'b')
                        | (b'b', b'r')
                        | (b'r', b'f')
                        | (b'f', b'r')
                        | (b'r', b't')
                        | (b't', b'r')
                )
            }
            _ => false,
        };
        if valid {
            let is_interpolated = prefix
                .bytes()
                .any(|b| matches!(b.to_ascii_lowercase(), b'f' | b't'));
            return Some((prefix_len, is_interpolated));
        }
    }
    None
}

fn skip_python_f_expr(cursor: &mut Cursor<'_>) {
    cursor.bump_char();
    let mut brace_depth = 1usize;
    let mut paren_or_bracket_depth = 0usize;
    let mut in_format_spec = false;
    while brace_depth > 0 && !cursor.is_eof() {
        let rest = cursor.rest();
        if !in_format_spec
            && let Some((prefix_len, is_interpolated)) =
                python_string_prefix(rest, cursor.prev_char())
        {
            skip_python_string(cursor, prefix_len, is_interpolated);
            continue;
        }
        if let Some(ch) = cursor.bump_char() {
            match ch {
                '{' => brace_depth += 1,
                '}' => brace_depth -= 1,
                '(' | '[' if !in_format_spec => paren_or_bracket_depth += 1,
                ')' | ']' if !in_format_spec => {
                    paren_or_bracket_depth = paren_or_bracket_depth.saturating_sub(1);
                }
                ':' if brace_depth == 1 && paren_or_bracket_depth == 0 => {
                    in_format_spec = true;
                }
                _ => {}
            }
        }
    }
}

fn skip_python_string(cursor: &mut Cursor<'_>, prefix_len: usize, is_interpolated: bool) {
    cursor.bump_chars(prefix_len);
    let Some(quote) = cursor.peek_char() else {
        return;
    };
    let triple = if quote == '\'' { "'''" } else { "\"\"\"" };
    let is_triple = cursor.rest().starts_with(triple);
    cursor.bump_chars(if is_triple { 3 } else { 1 });
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if rest.starts_with('\\') {
            cursor.bump_char();
            cursor.bump_char();
            continue;
        }
        if is_interpolated {
            if rest.starts_with("{{") || rest.starts_with("}}") {
                cursor.bump_chars(2);
                continue;
            }
            if rest.starts_with('{') {
                skip_python_f_expr(cursor);
                continue;
            }
        }
        if is_triple {
            if rest.starts_with(triple) {
                cursor.bump_chars(3);
                return;
            }
            cursor.bump_char();
        } else {
            let Some(ch) = cursor.bump_char() else {
                return;
            };
            if ch == quote || ch == '\n' {
                return;
            }
        }
    }
}

fn scan_python(source: &str) -> Vec<CommentSpan> {
    let mut cursor = Cursor::new(source);
    let mut comments = Vec::new();
    if cursor.rest().starts_with("#!") {
        cursor.consume_to_line_end();
        if cursor.peek_char() == Some('\n') {
            cursor.bump_char();
        }
    }
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if let Some((prefix_len, is_interpolated)) = python_string_prefix(rest, cursor.prev_char())
        {
            skip_python_string(&mut cursor, prefix_len, is_interpolated);
            continue;
        }
        if rest.starts_with('#') {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.consume_to_line_end();
            let raw = cursor.slice_from(start).trim_end_matches('\r');
            comments.push(CommentSpan {
                style: CommentStyle::Hash,
                line,
                column,
                raw: raw.to_owned(),
            });
            continue;
        }
        cursor.bump_char();
    }
    comments
}

fn swift_string_delimiter(rest: &str) -> Option<(usize, bool)> {
    let bytes = rest.as_bytes();
    let hashes = bytes.iter().take_while(|&&b| b == b'#').count();
    let after = &rest[hashes..];
    if after.starts_with("\"\"\"") {
        Some((hashes, true))
    } else if after.starts_with('"') {
        Some((hashes, false))
    } else {
        None
    }
}

fn swift_extended_regex_hashes(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let hashes = bytes.iter().take_while(|&&b| b == b'#').count();
    if hashes > 0 && bytes.get(hashes) == Some(&b'/') {
        Some(hashes)
    } else {
        None
    }
}

fn skip_swift_extended_regex(cursor: &mut Cursor<'_>, hashes: usize) {
    cursor.bump_chars(hashes + 1);
    while let Some(ch) = cursor.bump_char() {
        if ch == '/' && cursor.rest().len() >= hashes {
            let matches_hashes = cursor.rest().as_bytes()[..hashes]
                .iter()
                .all(|&b| b == b'#');
            if matches_hashes {
                cursor.bump_chars(hashes);
                return;
            }
        }
    }
}

fn skip_swift_string(
    cursor: &mut Cursor<'_>,
    hashes: usize,
    is_multiline: bool,
    comments: &mut Vec<CommentSpan>,
) {
    cursor.bump_chars(hashes + if is_multiline { 3 } else { 1 });
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if let Some(after_backslash) = rest.strip_prefix('\\') {
            let has_escape_hashes = after_backslash.len() >= hashes
                && after_backslash.as_bytes()[..hashes]
                    .iter()
                    .all(|&b| b == b'#');
            if has_escape_hashes {
                cursor.bump_chars(1 + hashes);
                if cursor.peek_char() == Some('(') {
                    cursor.bump_char();
                    scan_swift_segment(cursor, true, comments);
                } else {
                    cursor.bump_char();
                }
                continue;
            }
            cursor.bump_char();
            continue;
        }
        if is_multiline {
            if let Some(after_close) = rest.strip_prefix("\"\"\"")
                && after_close.len() >= hashes
                && after_close.as_bytes()[..hashes].iter().all(|&b| b == b'#')
            {
                cursor.bump_chars(3 + hashes);
                return;
            }
            cursor.bump_char();
        } else {
            if let Some(after_close) = rest.strip_prefix('"')
                && after_close.len() >= hashes
                && after_close.as_bytes()[..hashes].iter().all(|&b| b == b'#')
            {
                cursor.bump_chars(1 + hashes);
                return;
            }
            if cursor.bump_char() == Some('\n') {
                return;
            }
        }
    }
}

fn scan_swift_segment(
    cursor: &mut Cursor<'_>,
    stop_at_rparen: bool,
    comments: &mut Vec<CommentSpan>,
) {
    let mut nested_parens = 0usize;
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if let Some((hashes, is_multiline)) = swift_string_delimiter(rest) {
            skip_swift_string(cursor, hashes, is_multiline, comments);
            continue;
        }
        if let Some(hashes) = swift_extended_regex_hashes(rest) {
            skip_swift_extended_regex(cursor, hashes);
            continue;
        }
        if rest.starts_with("//") {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.consume_to_line_end();
            let raw = cursor.slice_from(start).trim_end_matches('\r');
            let style = if raw.starts_with("///") && !raw.starts_with("////") {
                CommentStyle::DocLine
            } else {
                CommentStyle::Line
            };
            comments.push(CommentSpan {
                style,
                line,
                column,
                raw: raw.to_owned(),
            });
            continue;
        }
        if rest.starts_with("/*") {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.bump_chars(2);
            let mut depth = 1usize;
            while depth > 0 && !cursor.is_eof() {
                if cursor.rest().starts_with("/*") {
                    cursor.bump_chars(2);
                    depth += 1;
                } else if cursor.rest().starts_with("*/") {
                    cursor.bump_chars(2);
                    depth -= 1;
                } else {
                    cursor.bump_char();
                }
            }
            let raw = cursor.slice_from(start);
            let style = if raw.starts_with("/**") && !raw.starts_with("/***") && raw != "/**/" {
                CommentStyle::DocBlock
            } else {
                CommentStyle::Block
            };
            comments.push(CommentSpan {
                style,
                line,
                column,
                raw: raw.to_owned(),
            });
            continue;
        }
        if let Some(ch) = cursor.bump_char()
            && stop_at_rparen
        {
            if ch == '(' {
                nested_parens += 1;
            } else if ch == ')' {
                if nested_parens == 0 {
                    return;
                }
                nested_parens -= 1;
            }
        }
    }
}

fn scan_swift(source: &str) -> Vec<CommentSpan> {
    let mut cursor = Cursor::new(source);
    let mut comments = Vec::new();
    if cursor.rest().starts_with("#!") {
        cursor.consume_to_line_end();
        if cursor.peek_char() == Some('\n') {
            cursor.bump_char();
        }
    }
    scan_swift_segment(&mut cursor, false, &mut comments);
    comments
}

fn is_js_ident_start(ch: char) -> bool {
    ch == '_' || ch == '$' || ch.is_alphabetic()
}

fn is_js_ident_continue(ch: char) -> bool {
    ch == '_' || ch == '$' || ch.is_alphanumeric()
}

fn js_keyword_allows_regex(ident: &str) -> bool {
    matches!(
        ident,
        "return"
            | "case"
            | "throw"
            | "in"
            | "of"
            | "instanceof"
            | "typeof"
            | "void"
            | "delete"
            | "new"
            | "yield"
            | "await"
            | "else"
            | "do"
            | "export"
            | "default"
    )
}

fn skip_js_regex(cursor: &mut Cursor<'_>) {
    cursor.bump_char();
    let mut in_char_class = false;
    while let Some(ch) = cursor.bump_char() {
        if ch == '\\' {
            if cursor.peek_char() != Some('\n') {
                cursor.bump_char();
            }
            continue;
        }
        if ch == '\n' {
            return;
        }
        if ch == '[' {
            in_char_class = true;
        } else if ch == ']' {
            in_char_class = false;
        } else if ch == '/' && !in_char_class {
            while cursor.peek_char().is_some_and(|c| c.is_ascii_alphabetic()) {
                cursor.bump_char();
            }
            return;
        }
    }
}

fn skip_js_template_literal(cursor: &mut Cursor<'_>, comments: &mut Vec<CommentSpan>) {
    cursor.bump_char();
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if rest.starts_with('\\') {
            cursor.bump_char();
            cursor.bump_char();
            continue;
        }
        if rest.starts_with("${") {
            cursor.bump_chars(2);
            scan_js_ts_segment(cursor, true, comments);
            continue;
        }
        if cursor.bump_char() == Some('`') {
            return;
        }
    }
}

fn scan_js_ts_segment(
    cursor: &mut Cursor<'_>,
    stop_at_rbrace: bool,
    comments: &mut Vec<CommentSpan>,
) {
    let mut regex_allowed = true;
    let mut nested_braces = 0usize;
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if rest.starts_with('"') {
            skip_quoted_with_escapes(cursor, '"', true);
            regex_allowed = false;
            continue;
        }
        if rest.starts_with('\'') {
            skip_quoted_with_escapes(cursor, '\'', true);
            regex_allowed = false;
            continue;
        }
        if rest.starts_with('`') {
            skip_js_template_literal(cursor, comments);
            regex_allowed = false;
            continue;
        }
        if rest.starts_with("//") {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.consume_to_line_end();
            let raw = cursor.slice_from(start).trim_end_matches('\r');
            comments.push(CommentSpan {
                style: CommentStyle::Line,
                line,
                column,
                raw: raw.to_owned(),
            });
            continue;
        }
        if rest.starts_with("/*") {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.bump_chars(2);
            while !cursor.is_eof() {
                if cursor.rest().starts_with("*/") {
                    cursor.bump_chars(2);
                    break;
                }
                cursor.bump_char();
            }
            let raw = cursor.slice_from(start);
            let style = if raw.starts_with("/**") && !raw.starts_with("/***") && raw != "/**/" {
                CommentStyle::DocBlock
            } else {
                CommentStyle::Block
            };
            comments.push(CommentSpan {
                style,
                line,
                column,
                raw: raw.to_owned(),
            });
            continue;
        }
        if rest.starts_with('/') && regex_allowed {
            skip_js_regex(cursor);
            regex_allowed = false;
            continue;
        }
        if let Some(ch) = cursor.peek_char() {
            if ch.is_whitespace() {
                cursor.bump_char();
                continue;
            }
            if is_js_ident_start(ch) {
                let start = cursor.pos;
                cursor.bump_char();
                while cursor.peek_char().is_some_and(is_js_ident_continue) {
                    cursor.bump_char();
                }
                let ident = cursor.slice_from(start);
                regex_allowed = js_keyword_allows_regex(ident);
                continue;
            }
            if ch.is_ascii_digit() {
                while cursor
                    .peek_char()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
                {
                    cursor.bump_char();
                }
                regex_allowed = false;
                continue;
            }
            if rest.starts_with("++") || rest.starts_with("--") {
                cursor.bump_chars(2);
                continue;
            }
            cursor.bump_char();
            if stop_at_rbrace {
                if ch == '{' {
                    nested_braces += 1;
                } else if ch == '}' {
                    if nested_braces == 0 {
                        return;
                    }
                    nested_braces -= 1;
                }
            }
            regex_allowed = !matches!(ch, ')' | ']');
        }
    }
}

fn scan_js_ts(source: &str) -> Vec<CommentSpan> {
    let mut cursor = Cursor::new(source);
    let mut comments = Vec::new();
    if cursor.rest().starts_with("#!") {
        cursor.consume_to_line_end();
        if cursor.peek_char() == Some('\n') {
            cursor.bump_char();
        }
    }
    scan_js_ts_segment(&mut cursor, false, &mut comments);
    comments
}

fn skip_sql_quoted(cursor: &mut Cursor<'_>, quote: char) {
    cursor.bump_char();
    while let Some(ch) = cursor.bump_char() {
        if ch == quote {
            if cursor.peek_char() == Some(quote) {
                cursor.bump_char();
            } else {
                return;
            }
        }
    }
}

fn scan_sql(source: &str) -> Vec<CommentSpan> {
    let mut cursor = Cursor::new(source);
    let mut comments = Vec::new();
    while !cursor.is_eof() {
        let rest = cursor.rest();
        if rest.starts_with('\'') {
            skip_sql_quoted(&mut cursor, '\'');
            continue;
        }
        if rest.starts_with('"') {
            skip_sql_quoted(&mut cursor, '"');
            continue;
        }
        if rest.starts_with("--") {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.consume_to_line_end();
            let raw = cursor.slice_from(start).trim_end_matches('\r');
            comments.push(CommentSpan {
                style: CommentStyle::SqlLine,
                line,
                column,
                raw: raw.to_owned(),
            });
            continue;
        }
        if rest.starts_with("/*") {
            let start = cursor.pos;
            let line = cursor.line;
            let column = cursor.column;
            cursor.bump_chars(2);
            while !cursor.is_eof() {
                if cursor.rest().starts_with("*/") {
                    cursor.bump_chars(2);
                    break;
                }
                cursor.bump_char();
            }
            comments.push(CommentSpan {
                style: CommentStyle::Block,
                line,
                column,
                raw: cursor.slice_from(start).to_owned(),
            });
            continue;
        }
        cursor.bump_char();
    }
    comments
}

fn scan_source(kind: SourceKind, source: &str) -> Vec<CommentSpan> {
    match kind {
        SourceKind::Rust => scan_rust(source),
        SourceKind::C => scan_c(source),
        SourceKind::Swift => scan_swift(source),
        SourceKind::JsTs => scan_js_ts(source),
        SourceKind::Sql => scan_sql(source),
        SourceKind::Shell => scan_shell(source),
        SourceKind::Python => scan_python(source),
    }
}

fn starts_with_ignore_ascii_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text.is_char_boundary(prefix.len())
        && text[..prefix.len()].eq_ignore_ascii_case(prefix)
}

fn is_valid_issue_reference(reference: &str) -> bool {
    if let Some(after_scheme) = reference.strip_prefix("https://") {
        return !after_scheme.is_empty() && !after_scheme.chars().any(char::is_whitespace);
    }
    if let Some(after_rfc) = reference.strip_prefix("RFC ") {
        return !after_rfc.trim().is_empty();
    }
    if let Some(digits) = reference.strip_prefix('#') {
        return !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    }
    false
}

fn looks_like_tag_attempt(body: &str, tag: &str) -> bool {
    if body.starts_with(tag) {
        return true;
    }
    if !starts_with_ignore_ascii_case(body, tag) {
        return false;
    }
    matches!(body.as_bytes().get(tag.len()), Some(b'(' | b':'))
}

fn classify_comment(comment: &CommentSpan) -> Result<AllowedException, ViolationReason> {
    let stripped = match comment.style {
        CommentStyle::DocLine | CommentStyle::DocBlock => {
            return Err(ViolationReason::DocCommentDisallowed);
        }
        CommentStyle::Line => comment.raw.strip_prefix("//").unwrap_or(&comment.raw),
        CommentStyle::Block => {
            let inner = comment.raw.strip_prefix("/*").unwrap_or(&comment.raw);
            let inner = inner.strip_suffix("*/").unwrap_or(inner);
            if inner.contains('\n') || inner.contains('\r') {
                return Err(ViolationReason::MultiLineCommentDisallowed);
            }
            inner
        }
        CommentStyle::Hash => comment.raw.strip_prefix('#').unwrap_or(&comment.raw),
        CommentStyle::SqlLine => comment.raw.strip_prefix("--").unwrap_or(&comment.raw),
    };
    let body = stripped.trim();
    if let Some(license) = body.strip_prefix("SPDX-License-Identifier:")
        && !license.trim().is_empty()
    {
        return Ok(AllowedException::SpdxLicense);
    }
    if looks_like_tag_attempt(body, "EXTERNAL") {
        if let Some(after_open) = body.strip_prefix("EXTERNAL(")
            && let Some((source, rest)) = after_open.split_once(')')
            && let Some(reason) = rest.strip_prefix(':')
            && !source.trim().is_empty()
            && !reason.trim().is_empty()
        {
            return Ok(AllowedException::ExternalConstraint);
        }
        return Err(ViolationReason::MalformedExternalTag);
    }
    if looks_like_tag_attempt(body, "ISSUE") {
        if let Some(after_open) = body.strip_prefix("ISSUE(")
            && let Some((reference, rest)) = after_open.split_once(')')
            && let Some(reason) = rest.strip_prefix(':')
            && is_valid_issue_reference(reference.trim())
            && !reason.trim().is_empty()
        {
            return Ok(AllowedException::IssueReference);
        }
        return Err(ViolationReason::MalformedIssueTag);
    }
    Err(ViolationReason::DisallowedComment)
}

fn format_snippet(raw: &str) -> String {
    let single_line = raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = single_line.chars();
    let truncated: String = chars.by_ref().take(MAX_SNIPPET_CHARS).collect();
    if chars.next().is_some() {
        format!("{truncated}...")
    } else {
        truncated
    }
}

fn format_violation_report(root: &Path, violations: &[Violation]) -> String {
    let mut out = format!("Found {} disallowed comment(s):\n", violations.len());
    for violation in violations {
        let rel = violation.path.strip_prefix(root).unwrap_or(&violation.path);
        out.push_str(&format!(
            "{}:{}:{} [{}] {}\n",
            rel.display(),
            violation.span.line,
            violation.span.column,
            violation.span.style.label(),
            format_snippet(&violation.span.raw),
        ));
        if violation.reason != ViolationReason::DisallowedComment {
            out.push_str(&format!("  reason: {}\n", violation.reason.message()));
        }
    }
    out.push('\n');
    out.push_str(FIX_GUIDANCE);
    out
}

fn scan_project(root: &Path) -> io::Result<Vec<Violation>> {
    let files = collect_source_files(root)?;
    let mut violations = Vec::new();
    for (path, kind) in files {
        let source = fs::read_to_string(&path)?;
        for span in scan_source(kind, &source) {
            if let Err(reason) = classify_comment(&span) {
                violations.push(Violation {
                    path: path.clone(),
                    span,
                    reason,
                });
            }
        }
    }
    Ok(violations)
}

#[test]
fn project_has_no_disallowed_comments() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let violations = scan_project(root).expect("failed to scan project source files");
    assert!(
        violations.is_empty(),
        "{}",
        format_violation_report(root, &violations)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(style: CommentStyle, raw: &str) -> CommentSpan {
        CommentSpan {
            style,
            line: 1,
            column: 1,
            raw: raw.to_owned(),
        }
    }

    #[test]
    fn classifies_extensions_and_shebangs() {
        assert_eq!(
            classify_extension(Path::new("src/main.rs")),
            Some(SourceKind::Rust)
        );
        assert_eq!(
            classify_extension(Path::new("src/video.c")),
            Some(SourceKind::C)
        );
        assert_eq!(
            classify_extension(Path::new("include/video.h")),
            Some(SourceKind::C)
        );
        assert_eq!(
            classify_extension(Path::new("ios/Lumenfin/App/LumenfinApp.swift")),
            Some(SourceKind::Swift)
        );
        assert_eq!(
            classify_extension(Path::new("sync-server/src/index.ts")),
            Some(SourceKind::JsTs)
        );
        assert_eq!(
            classify_extension(Path::new("sync-server/dev-server.mjs")),
            Some(SourceKind::JsTs)
        );
        assert_eq!(
            classify_extension(Path::new("sync-server/schema.sql")),
            Some(SourceKind::Sql)
        );
        assert_eq!(
            classify_extension(Path::new("scripts/package.sh")),
            Some(SourceKind::Shell)
        );
        assert_eq!(
            classify_extension(Path::new("tests/nightly.py")),
            Some(SourceKind::Python)
        );
        assert_eq!(classify_extension(Path::new("README.md")), None);
        assert_eq!(classify_extension(Path::new("Cargo.toml")), None);

        assert_eq!(
            classify_shebang("#!/usr/bin/env python3"),
            Some(SourceKind::Python)
        );
        assert_eq!(
            classify_shebang("#!/usr/bin/python"),
            Some(SourceKind::Python)
        );
        assert_eq!(
            classify_shebang("#!/usr/bin/env bash"),
            Some(SourceKind::Shell)
        );
        assert_eq!(classify_shebang("#!/bin/sh"), Some(SourceKind::Shell));
        assert_eq!(
            classify_shebang("#!/usr/bin/env node"),
            Some(SourceKind::JsTs)
        );
        assert_eq!(
            classify_shebang("#!/usr/bin/env swift"),
            Some(SourceKind::Swift)
        );
        assert_eq!(classify_shebang("#!/usr/bin/env ruby"), None);
        assert_eq!(classify_shebang("# just a comment"), None);
    }

    #[test]
    fn scans_swift_comments_and_ignores_strings_interpolations_and_extended_delimiters() {
        let src = concat!(
            "#!/usr/bin/env swift\n",
            "let url = \"https://example.com /* not comment */\"\n",
            "let interp = \"value: \\(compute(/* inside interp */ 1))\" // trailing\n",
            "let raw = #\"// not comment \\\" /* nope */\"#\n",
            "let rawInterp = #\"x = \\#(foo(1 /* raw interp */))\"#\n",
            "let multi = \"\"\"\n",
            "// inside multiline\n",
            "/* still string */\n",
            "\"\"\"\n",
            "let rx = #/https?://[^/]+/#\n",
            "/// doc line\n",
            "//// four slashes\n",
            "/* outer /* nested */ end */\n",
            "/** doc block */\n",
            "/**/\n",
        );
        let found = scan_swift(src);
        assert_eq!(
            found,
            vec![
                CommentSpan {
                    style: CommentStyle::Block,
                    line: 3,
                    column: 32,
                    raw: "/* inside interp */".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Line,
                    line: 3,
                    column: 57,
                    raw: "// trailing".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Block,
                    line: 5,
                    column: 32,
                    raw: "/* raw interp */".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::DocLine,
                    line: 11,
                    column: 1,
                    raw: "/// doc line".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Line,
                    line: 12,
                    column: 1,
                    raw: "//// four slashes".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Block,
                    line: 13,
                    column: 1,
                    raw: "/* outer /* nested */ end */".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::DocBlock,
                    line: 14,
                    column: 1,
                    raw: "/** doc block */".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Block,
                    line: 15,
                    column: 1,
                    raw: "/**/".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn scans_js_ts_comments_and_ignores_strings_templates_and_regexes() {
        let src = concat!(
            "#!/usr/bin/env node\n",
            "const url = \"https://example.com\" + '/* single */'; // trailing\n",
            "const tpl = `http://${host /* interp */}/v1`;\n",
            "const rx = /^https?:\\/\\/[a-z/]+$/i;\n",
            "const ratio = total / count; // division not regex\n",
            "function check(s: string) { return /\\/\\/not-comment/.test(s); }\n",
            "/** jsdoc */\n",
            "/* block */\n",
        );
        let found = scan_js_ts(src);
        assert_eq!(
            found,
            vec![
                CommentSpan {
                    style: CommentStyle::Line,
                    line: 2,
                    column: 53,
                    raw: "// trailing".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Block,
                    line: 3,
                    column: 28,
                    raw: "/* interp */".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Line,
                    line: 5,
                    column: 30,
                    raw: "// division not regex".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::DocBlock,
                    line: 7,
                    column: 1,
                    raw: "/** jsdoc */".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Block,
                    line: 8,
                    column: 1,
                    raw: "/* block */".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn scans_sql_comments_and_ignores_quoted_literals() {
        let src = concat!(
            "SELECT '-- not comment '' /* still */' AS \"-- col\"; -- real sql\n",
            "/* block sql */ SELECT 1;\n",
        );
        let found = scan_sql(src);
        assert_eq!(
            found,
            vec![
                CommentSpan {
                    style: CommentStyle::SqlLine,
                    line: 1,
                    column: 53,
                    raw: "-- real sql".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Block,
                    line: 2,
                    column: 1,
                    raw: "/* block sql */".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn scans_rust_comments_and_ignores_strings_chars_and_lifetimes() {
        let src = concat!(
            "fn demo<'a, 'static_like>(x: &'a str, y: &'static str) -> &'a str {\n",
            "    let a = \"// not comment \\\" /* still string */\";\n",
            "    let b = b\"// byte string \\\\\"; // real line\n",
            "    let c = c\"/* c string */\";\n",
            "    let r0 = r\"C:\\\"; // after raw\n",
            "    let r1 = r#\"/* raw \" still raw */\"#;\n",
            "    let br1 = br##\"// \"# not comment\"##;\n",
            "    let cr1 = cr#\"/// not doc\"#;\n",
            "    let quote_char = '\"';\n",
            "    let slash_char = '/';\n",
            "    let esc_quote = '\\'';\n",
            "    let esc_dquote = '\\\"';\n",
            "    let hex_char = '\\x22';\n",
            "    let uni_char = '\\u{22}';\n",
            "    let byte_quote = b'\"';\n",
            "    'outer: loop {\n",
            "        break 'outer;\n",
            "    }\n",
            "    /// outer doc\n",
            "    //// four slashes\n",
            "    //! inner doc\n",
            "    /* outer /* nested */ end */\n",
            "    /** doc block /* nested */ */\n",
            "    /*! inner doc block */\n",
            "    /**/\n",
            "    /*** triple star */\n",
            "    let r#type = 1;\n",
            "    let _ = (a, b, c, r0, r1, br1, cr1, quote_char, slash_char, esc_quote, esc_dquote, hex_char, uni_char, byte_quote, r#type, y);\n",
            "    x\n",
            "}\n",
        );

        let found = scan_rust(src);
        let expected = vec![
            CommentSpan {
                style: CommentStyle::Line,
                line: 3,
                column: 35,
                raw: "// real line".to_owned(),
            },
            CommentSpan {
                style: CommentStyle::Line,
                line: 5,
                column: 22,
                raw: "// after raw".to_owned(),
            },
            CommentSpan {
                style: CommentStyle::DocLine,
                line: 19,
                column: 5,
                raw: "/// outer doc".to_owned(),
            },
            CommentSpan {
                style: CommentStyle::Line,
                line: 20,
                column: 5,
                raw: "//// four slashes".to_owned(),
            },
            CommentSpan {
                style: CommentStyle::DocLine,
                line: 21,
                column: 5,
                raw: "//! inner doc".to_owned(),
            },
            CommentSpan {
                style: CommentStyle::Block,
                line: 22,
                column: 5,
                raw: "/* outer /* nested */ end */".to_owned(),
            },
            CommentSpan {
                style: CommentStyle::DocBlock,
                line: 23,
                column: 5,
                raw: "/** doc block /* nested */ */".to_owned(),
            },
            CommentSpan {
                style: CommentStyle::DocBlock,
                line: 24,
                column: 5,
                raw: "/*! inner doc block */".to_owned(),
            },
            CommentSpan {
                style: CommentStyle::Block,
                line: 25,
                column: 5,
                raw: "/**/".to_owned(),
            },
            CommentSpan {
                style: CommentStyle::Block,
                line: 26,
                column: 5,
                raw: "/*** triple star */".to_owned(),
            },
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn scans_rust_multibyte_column_and_adjacent_raw_string_quotes() {
        let src = "let s = \"café\"; // utf8 col\nlet r = r#\"a \"\"#; // after\n";
        let found = scan_rust(src);
        assert_eq!(
            found,
            vec![
                CommentSpan {
                    style: CommentStyle::Line,
                    line: 1,
                    column: 17,
                    raw: "// utf8 col".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Line,
                    line: 2,
                    column: 19,
                    raw: "// after".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn scans_c_comments_and_ignores_strings_chars_and_preprocessor() {
        let src = concat!(
            "#define FOO \"// not a comment\"\n",
            "const char *s = \"escaped \\\" /* not block */ \\\\\"; // c line\n",
            "char q = '\"'; char e = '\\'';\n",
            "/* non-nested /* closes here */ // after block\n",
        );
        let found = scan_c(src);
        assert_eq!(
            found,
            vec![
                CommentSpan {
                    style: CommentStyle::Line,
                    line: 2,
                    column: 50,
                    raw: "// c line".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Block,
                    line: 4,
                    column: 1,
                    raw: "/* non-nested /* closes here */".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Line,
                    line: 4,
                    column: 33,
                    raw: "// after block".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn scans_shell_comments_and_handles_shebang_quotes_expansions_and_heredocs() {
        let src = concat!(
            "#!/usr/bin/env bash\n",
            "echo '# single' \"# double \\\" # still\" \\#escaped $# ${#var} ${var#pre} word#mid\n",
            "cd \"$(dirname \"$0\")/..\" # after subshell\n",
            "cmd; # after semicolon\n",
            "cat <<< \"# here-string\" && # after and\n",
            "cat <<'EOF' # header comment\n",
            "# inside single-quoted heredoc\n",
            "EOF\n",
            "cat <<-\"END\"\n",
            "\t# inside tabbed heredoc\n",
            "\t\tEND\n",
            "cat <<ONE <<TWO\n",
            "# in one\n",
            "ONE\n",
            "# in two\n",
            "TWO\n",
            "(true)#after paren\n",
            "#!/bin/sh\n",
        );
        let found = scan_shell(src);
        assert_eq!(
            found,
            vec![
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 3,
                    column: 25,
                    raw: "# after subshell".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 4,
                    column: 6,
                    raw: "# after semicolon".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 5,
                    column: 28,
                    raw: "# after and".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 6,
                    column: 13,
                    raw: "# header comment".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 17,
                    column: 7,
                    raw: "#after paren".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 18,
                    column: 1,
                    raw: "#!/bin/sh".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn scans_python_comments_and_ignores_shebang_and_all_string_forms() {
        let src = concat!(
            "#!/usr/bin/env python3\n",
            "\"\"\"Module docstring # not a comment.\"\"\"\n",
            "a = '# single \\' # still' # line one\n",
            "b = \"# double \\\\\" # after escaped slash\n",
            "c = '''\n",
            "# inside triple single\n",
            "'''\n",
            "d = r\"# raw\" + RB\"\"\"# raw bytes\"\"\" + u'# unicode' + FR'''# fraw''' + t\"# template\"\n",
            "e = \"\" # after empty string\n",
            "f = f\"{val:#x}\" + f\"{d[\"#key\"]:'<10}\" # after fstring\n",
            "g = a or\"# adjacent\" # after keyword string\n",
            "#!/usr/bin/env python3\n",
        );
        let found = scan_python(src);
        assert_eq!(
            found,
            vec![
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 3,
                    column: 27,
                    raw: "# line one".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 4,
                    column: 19,
                    raw: "# after escaped slash".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 9,
                    column: 8,
                    raw: "# after empty string".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 10,
                    column: 39,
                    raw: "# after fstring".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 11,
                    column: 22,
                    raw: "# after keyword string".to_owned(),
                },
                CommentSpan {
                    style: CommentStyle::Hash,
                    line: 12,
                    column: 1,
                    raw: "#!/usr/bin/env python3".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn classifies_allowed_exceptions_and_rejects_malformed_or_disallowed_comments() {
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// SPDX-License-Identifier: MIT")),
            Ok(AllowedException::SpdxLicense)
        );
        assert_eq!(
            classify_comment(&span(
                CommentStyle::Block,
                "/* SPDX-License-Identifier: Apache-2.0 OR MIT */"
            )),
            Ok(AllowedException::SpdxLicense)
        );
        assert_eq!(
            classify_comment(&span(
                CommentStyle::Hash,
                "# EXTERNAL(libmpv): requires bgr0 software render target"
            )),
            Ok(AllowedException::ExternalConstraint)
        );
        assert_eq!(
            classify_comment(&span(
                CommentStyle::Line,
                "// ISSUE(https://github.com/org/repo/issues/42): upstream race workaround"
            )),
            Ok(AllowedException::IssueReference)
        );
        assert_eq!(
            classify_comment(&span(
                CommentStyle::Line,
                "// ISSUE(RFC 5545): iCalendar lines require CRLF"
            )),
            Ok(AllowedException::IssueReference)
        );
        assert_eq!(
            classify_comment(&span(
                CommentStyle::Hash,
                "# ISSUE(#123): remove after upgrade"
            )),
            Ok(AllowedException::IssueReference)
        );

        assert_eq!(
            classify_comment(&span(
                CommentStyle::SqlLine,
                "-- EXTERNAL(SQLite): PRAGMA foreign_keys must be enabled per connection"
            )),
            Ok(AllowedException::ExternalConstraint)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::SqlLine, "-- ordinary sql comment")),
            Err(ViolationReason::DisallowedComment)
        );

        assert_eq!(
            classify_comment(&span(
                CommentStyle::DocLine,
                "/// EXTERNAL(libmpv): doc comments are still rejected"
            )),
            Err(ViolationReason::DocCommentDisallowed)
        );
        assert_eq!(
            classify_comment(&span(
                CommentStyle::DocBlock,
                "/** SPDX-License-Identifier: MIT */"
            )),
            Err(ViolationReason::DocCommentDisallowed)
        );
        assert_eq!(
            classify_comment(&span(
                CommentStyle::Block,
                "/* EXTERNAL(libmpv):\nmulti-line rejected */"
            )),
            Err(ViolationReason::MultiLineCommentDisallowed)
        );

        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// external(libmpv): wrong case")),
            Err(ViolationReason::MalformedExternalTag)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// EXTERNAL(): missing source")),
            Err(ViolationReason::MalformedExternalTag)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// EXTERNAL(libmpv):   ")),
            Err(ViolationReason::MalformedExternalTag)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// EXTERNAL(a)b): stray paren")),
            Err(ViolationReason::MalformedExternalTag)
        );
        assert_eq!(
            classify_comment(&span(
                CommentStyle::Line,
                "// EXTERNAL libmpv: missing parens"
            )),
            Err(ViolationReason::MalformedExternalTag)
        );

        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// issue(#1): wrong case")),
            Err(ViolationReason::MalformedIssueTag)
        );
        assert_eq!(
            classify_comment(&span(
                CommentStyle::Line,
                "// ISSUE(http://example.com): not https"
            )),
            Err(ViolationReason::MalformedIssueTag)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// ISSUE(https://): empty url")),
            Err(ViolationReason::MalformedIssueTag)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// ISSUE(RFC ): missing number")),
            Err(ViolationReason::MalformedIssueTag)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// ISSUE(#): missing digits")),
            Err(ViolationReason::MalformedIssueTag)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// ISSUE(#12a): non-digit")),
            Err(ViolationReason::MalformedIssueTag)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// ISSUE(#12):   ")),
            Err(ViolationReason::MalformedIssueTag)
        );

        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// SPDX-License-Identifier:   ")),
            Err(ViolationReason::DisallowedComment)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// ordinary explanation")),
            Err(ViolationReason::DisallowedComment)
        );
        assert_eq!(
            classify_comment(&span(
                CommentStyle::Line,
                "// External mpv active playback bar"
            )),
            Err(ViolationReason::DisallowedComment)
        );
        assert_eq!(
            classify_comment(&span(CommentStyle::Line, "// Issue with sorting")),
            Err(ViolationReason::DisallowedComment)
        );
    }

    #[test]
    fn formats_violation_report_with_locations_and_guidance() {
        let root = Path::new("/repo");
        let violations = vec![
            Violation {
                path: PathBuf::from("/repo/src/demo.rs"),
                span: CommentSpan {
                    style: CommentStyle::Line,
                    line: 12,
                    column: 5,
                    raw: "// leftover note".to_owned(),
                },
                reason: ViolationReason::DisallowedComment,
            },
            Violation {
                path: PathBuf::from("/repo/src/demo.rs"),
                span: CommentSpan {
                    style: CommentStyle::DocLine,
                    line: 20,
                    column: 1,
                    raw: "/// public doc".to_owned(),
                },
                reason: ViolationReason::DocCommentDisallowed,
            },
        ];
        let report = format_violation_report(root, &violations);
        assert!(report.contains("src/demo.rs:12:5 [line] // leftover note"));
        assert!(report.contains("src/demo.rs:20:1 [doc-line] /// public doc"));
        assert!(report.contains(FIX_GUIDANCE));
    }

    #[test]
    fn collects_source_files_deterministically_and_skips_ignored_dirs() {
        let unique = format!(
            "lumenfin-no-comments-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system time before unix epoch")
                .as_nanos()
        );
        let root = std::env::temp_dir().join(unique);
        fs::create_dir_all(root.join("src")).expect("create src dir");
        fs::create_dir_all(root.join(".agents/scripts")).expect("create .agents dir");
        for skipped in SKIPPED_DIRS {
            fs::create_dir_all(root.join(skipped)).expect("create skipped dir");
            fs::write(root.join(skipped).join("ignored.rs"), "// skipped\n")
                .expect("write skipped file");
        }

        fs::write(root.join("src/b.rs"), "fn b() {}\n").expect("write b.rs");
        fs::write(root.join("src/a.c"), "int a = 0;\n").expect("write a.c");
        fs::write(root.join("src/h.h"), "#define X 1\n").expect("write h.h");
        fs::write(root.join("src/note.md"), "# markdown\n").expect("write note.md");
        fs::write(
            root.join(".agents/scripts/py-tool"),
            "#!/usr/bin/env python3\nprint(1)\n",
        )
        .expect("write py-tool");
        fs::write(root.join(".agents/scripts/sh-tool"), "#!/bin/sh\necho ok\n")
            .expect("write sh-tool");
        fs::write(
            root.join(".agents/scripts/node-tool"),
            "#!/usr/bin/env node\nconsole.log(1)\n",
        )
        .expect("write node-tool");
        fs::write(root.join(".agents/scripts/bin-tool"), [0xffu8, 0xfe, 0x00])
            .expect("write bin-tool");

        let collected = collect_source_files(&root).expect("collect source files");
        let _ = fs::remove_dir_all(&root);

        let relative: Vec<(String, SourceKind)> = collected
            .into_iter()
            .map(|(path, kind)| {
                let rel = path
                    .strip_prefix(&root)
                    .expect("path inside root")
                    .to_string_lossy()
                    .replace('\\', "/");
                (rel, kind)
            })
            .collect();

        assert_eq!(
            relative,
            vec![
                (".agents/scripts/node-tool".to_owned(), SourceKind::JsTs),
                (".agents/scripts/py-tool".to_owned(), SourceKind::Python),
                (".agents/scripts/sh-tool".to_owned(), SourceKind::Shell),
                ("src/a.c".to_owned(), SourceKind::C),
                ("src/b.rs".to_owned(), SourceKind::Rust),
                ("src/h.h".to_owned(), SourceKind::C),
            ]
        );
    }
}
