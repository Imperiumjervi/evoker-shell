//! Pure Rust recursive-descent calculator for the launcher (`= <expr>`).
//!
//! Supports `+`, `-`, `*`, `/`, `%`, `^` (right-associative), unary `+/-`, parentheses `()`,
//! decimals, constants (`pi`, `e`), and basic functions (`sqrt(...)`, `abs(...)`). Never panics.

use evoker_core::i18n::{ResolvedLang, TextKey, tr_for};

const MAX_DEPTH: usize = 64;

/// Typed calculator evaluation error mapped to localized [`TextKey`] messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalcError {
    InvalidExpr,
    OutOfRange,
    TooDeep,
    DivZero,
    ModZero,
    UndefPower,
    MissingParen,
    Incomplete,
    InvalidChar,
    InvalidNumber,
    InvalidIdent,
    NegativeSqrt,
    UnknownFn,
    UnknownConst,
}

impl CalcError {
    #[must_use]
    pub const fn text_key(self) -> TextKey {
        match self {
            Self::InvalidExpr => TextKey::CalcErrInvalidExpr,
            Self::OutOfRange => TextKey::CalcErrOutOfRange,
            Self::TooDeep => TextKey::CalcErrTooDeep,
            Self::DivZero => TextKey::CalcErrDivZero,
            Self::ModZero => TextKey::CalcErrModZero,
            Self::UndefPower => TextKey::CalcErrUndefPower,
            Self::MissingParen => TextKey::CalcErrMissingParen,
            Self::Incomplete => TextKey::CalcErrIncomplete,
            Self::InvalidChar => TextKey::CalcErrInvalidChar,
            Self::InvalidNumber => TextKey::CalcErrInvalidNumber,
            Self::InvalidIdent => TextKey::CalcErrInvalidIdent,
            Self::NegativeSqrt => TextKey::CalcErrNegativeSqrt,
            Self::UnknownFn => TextKey::CalcErrUnknownFn,
            Self::UnknownConst => TextKey::CalcErrUnknownConst,
        }
    }

    #[must_use]
    pub const fn message(self, lang: ResolvedLang) -> &'static str {
        tr_for(lang, self.text_key())
    }
}

/// Evaluation result rendered live inside `evoker:launcher` when query starts with `=`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalcOutcome {
    Empty,
    Value(String),
    Error(CalcError),
}

/// Evaluates `expr` (the slice after `=`) into a formatted string or user-facing error.
#[must_use]
pub fn eval_expression(expr: &str) -> CalcOutcome {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return CalcOutcome::Empty;
    }
    let mut parser = Parser::new(trimmed);
    match parser.parse_expr(0) {
        Ok(val) => {
            parser.skip_ws();
            if parser.peek().is_some() {
                return CalcOutcome::Error(CalcError::InvalidExpr);
            }
            if !val.is_finite() {
                return CalcOutcome::Error(CalcError::OutOfRange);
            }
            CalcOutcome::Value(format_calc_number(val))
        }
        Err(err) => CalcOutcome::Error(err),
    }
}

/// Formats a finite `f64` cleanly without trailing `.0` noise.
#[must_use]
pub fn format_calc_number(value: f64) -> String {
    let v = if value == 0.0 || value.abs() < 1e-12 {
        0.0
    } else {
        value
    };
    if v.abs() < 1e15 && (v - v.round()).abs() < 1e-9 {
        #[allow(clippy::cast_possible_truncation)]
        return format!("{}", v.round() as i64);
    }
    let s = format!("{v:.10}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    const fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn parse_expr(&mut self, depth: usize) -> Result<f64, CalcError> {
        if depth > MAX_DEPTH {
            return Err(CalcError::TooDeep);
        }
        let mut lhs = self.parse_term(depth + 1)?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'+') => {
                    self.bump();
                    lhs += self.parse_term(depth + 1)?;
                }
                Some(b'-') => {
                    self.bump();
                    lhs -= self.parse_term(depth + 1)?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self, depth: usize) -> Result<f64, CalcError> {
        let mut lhs = self.parse_power(depth + 1)?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'*') => {
                    self.bump();
                    lhs *= self.parse_power(depth + 1)?;
                }
                Some(b'/') => {
                    self.bump();
                    let rhs = self.parse_power(depth + 1)?;
                    if rhs == 0.0 {
                        return Err(CalcError::DivZero);
                    }
                    lhs /= rhs;
                }
                Some(b'%') => {
                    self.bump();
                    let rhs = self.parse_power(depth + 1)?;
                    if rhs == 0.0 {
                        return Err(CalcError::ModZero);
                    }
                    lhs %= rhs;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_power(&mut self, depth: usize) -> Result<f64, CalcError> {
        let base = self.parse_unary(depth + 1)?;
        self.skip_ws();
        if self.peek() == Some(b'^') {
            self.bump();
            let exp = self.parse_power(depth + 1)?;
            let out = base.powf(exp);
            if !out.is_finite() {
                return Err(CalcError::UndefPower);
            }
            return Ok(out);
        }
        Ok(base)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<f64, CalcError> {
        if depth > MAX_DEPTH {
            return Err(CalcError::TooDeep);
        }
        self.skip_ws();
        match self.peek() {
            Some(b'+') => {
                self.bump();
                self.parse_unary(depth + 1)
            }
            Some(b'-') => {
                self.bump();
                Ok(-self.parse_unary(depth + 1)?)
            }
            _ => self.parse_primary(depth + 1),
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Result<f64, CalcError> {
        if depth > MAX_DEPTH {
            return Err(CalcError::TooDeep);
        }
        self.skip_ws();
        match self.peek() {
            Some(b'(') => {
                self.bump();
                let val = self.parse_expr(depth + 1)?;
                self.skip_ws();
                if self.bump() != Some(b')') {
                    return Err(CalcError::MissingParen);
                }
                Ok(val)
            }
            Some(b'0'..=b'9' | b'.') => self.parse_number(),
            Some(b) if b.is_ascii_alphabetic() => self.parse_ident(depth + 1),
            None => Err(CalcError::Incomplete),
            Some(_) => Err(CalcError::InvalidChar),
        }
    }

    fn parse_number(&mut self) -> Result<f64, CalcError> {
        let start = self.pos;
        let mut saw_dot = false;
        let mut saw_digit = false;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                saw_digit = true;
                self.pos += 1;
            } else if b == b'.' && !saw_dot {
                saw_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if !saw_digit {
            return Err(CalcError::InvalidNumber);
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| CalcError::InvalidNumber)?;
        slice.parse::<f64>().map_err(|_| CalcError::InvalidNumber)
    }

    fn parse_ident(&mut self, depth: usize) -> Result<f64, CalcError> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || b == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let raw = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| CalcError::InvalidIdent)?;
        let name = raw.to_ascii_lowercase();
        self.skip_ws();
        if self.peek() == Some(b'(') {
            self.bump();
            let arg = self.parse_expr(depth + 1)?;
            self.skip_ws();
            if self.bump() != Some(b')') {
                return Err(CalcError::MissingParen);
            }
            match name.as_str() {
                "sqrt" => {
                    if arg < 0.0 {
                        Err(CalcError::NegativeSqrt)
                    } else {
                        Ok(arg.sqrt())
                    }
                }
                "abs" => Ok(arg.abs()),
                _ => Err(CalcError::UnknownFn),
            }
        } else {
            match name.as_str() {
                "pi" => Ok(std::f64::consts::PI),
                "e" => Ok(std::f64::consts::E),
                _ => Err(CalcError::UnknownConst),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_precedence_parens_power_and_unary() {
        assert_eq!(
            eval_expression("(120 * 3) / 4"),
            CalcOutcome::Value("90".to_owned())
        );
        assert_eq!(
            eval_expression("2 + 3 * 4"),
            CalcOutcome::Value("14".to_owned())
        );
        assert_eq!(
            eval_expression("2 ^ 3 ^ 2"),
            CalcOutcome::Value("512".to_owned())
        );
        assert_eq!(
            eval_expression("-5 + 12.5"),
            CalcOutcome::Value("7.5".to_owned())
        );
        assert_eq!(
            eval_expression("10 % 3"),
            CalcOutcome::Value("1".to_owned())
        );
    }

    #[test]
    fn evaluates_sqrt_and_constants() {
        assert_eq!(
            eval_expression("sqrt(81)"),
            CalcOutcome::Value("9".to_owned())
        );
        assert_eq!(
            eval_expression("sqrt(2)^2"),
            CalcOutcome::Value("2".to_owned())
        );
        assert!(matches!(eval_expression("pi"), CalcOutcome::Value(s) if s.starts_with("3.14159")));
        assert!(matches!(eval_expression("e"), CalcOutcome::Value(s) if s.starts_with("2.71828")));
    }

    #[test]
    fn handles_division_by_zero_and_incomplete_expressions_safely() {
        assert_eq!(eval_expression(""), CalcOutcome::Empty);
        assert_eq!(
            eval_expression("10 / 0"),
            CalcOutcome::Error(CalcError::DivZero)
        );
        assert_eq!(
            eval_expression("sqrt(-4)"),
            CalcOutcome::Error(CalcError::NegativeSqrt)
        );
        assert_eq!(
            eval_expression("(2 + 3"),
            CalcOutcome::Error(CalcError::MissingParen)
        );
        assert_eq!(
            eval_expression("2 +"),
            CalcOutcome::Error(CalcError::Incomplete)
        );
        assert_eq!(
            CalcError::DivZero.message(ResolvedLang::En),
            "Division by zero"
        );
        assert_eq!(
            CalcError::DivZero.message(ResolvedLang::Es),
            "División por cero"
        );
    }
}
