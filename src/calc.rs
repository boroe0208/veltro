//! Safe, local arithmetic evaluator for quick `=` calculations (no shell or external commands).

const MAX_INPUT_LEN: usize = 512;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcError {
    Empty,
    TooLong,
    TooDeep,
    DivisionByZero,
    Overflow,
    InvalidSyntax,
}

impl CalcError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Empty => "Type an expression, e.g. =2+3*4 or =(12.5 + 7.5) / 4",
            Self::TooLong => "Expression is too long",
            Self::TooDeep => "Expression is nested too deeply",
            Self::DivisionByZero => "Cannot divide by zero",
            Self::Overflow => "Result is too large",
            Self::InvalidSyntax => "Use numbers, + - * /, and parentheses",
        }
    }
}

/// Returns the expression following a leading `=` prefix, if present.
pub fn parse_query(query: &str) -> Option<&str> {
    query.trim_start().strip_prefix('=').map(str::trim)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Token {
    Number(f64),
    Plus,
    Minus,
    Star,
    Slash,
    LParen,
    RParen,
}

fn tokenize(input: &str) -> Result<Vec<Token>, CalcError> {
    if input.len() > MAX_INPUT_LEN {
        return Err(CalcError::TooLong);
    }
    let mut tokens = Vec::new();
    let mut chars = input.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        match ch {
            c if c.is_whitespace() => continue,
            '+' => tokens.push(Token::Plus),
            '-' | '\u{2212}' => tokens.push(Token::Minus),
            '*' | '\u{00d7}' => tokens.push(Token::Star),
            '/' | '\u{00f7}' => tokens.push(Token::Slash),
            '(' => tokens.push(Token::LParen),
            ')' => tokens.push(Token::RParen),
            '0'..='9' | '.' => {
                let mut end = start + ch.len_utf8();
                let mut saw_dot = ch == '.';
                let mut saw_digit = ch.is_ascii_digit();
                while let Some(&(idx, next)) = chars.peek() {
                    if next.is_ascii_digit() {
                        saw_digit = true;
                        end = idx + next.len_utf8();
                        chars.next();
                    } else if next == '.' {
                        if saw_dot {
                            return Err(CalcError::InvalidSyntax);
                        }
                        saw_dot = true;
                        end = idx + next.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                if !saw_digit {
                    return Err(CalcError::InvalidSyntax);
                }
                let value: f64 = input[start..end]
                    .parse()
                    .map_err(|_| CalcError::InvalidSyntax)?;
                if !value.is_finite() {
                    return Err(CalcError::Overflow);
                }
                tokens.push(Token::Number(value));
            }
            _ => return Err(CalcError::InvalidSyntax),
        }
    }
    Ok(tokens)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.peek()?;
        self.pos += 1;
        Some(token)
    }

    fn parse_expr(&mut self, depth: usize) -> Result<f64, CalcError> {
        let mut lhs = self.parse_term(depth)?;
        while let Some(op @ (Token::Plus | Token::Minus)) = self.peek() {
            self.next();
            let rhs = self.parse_term(depth)?;
            lhs = match op {
                Token::Plus => lhs + rhs,
                Token::Minus => lhs - rhs,
                _ => unreachable!(),
            };
            if !lhs.is_finite() {
                return Err(CalcError::Overflow);
            }
        }
        Ok(lhs)
    }

    fn parse_term(&mut self, depth: usize) -> Result<f64, CalcError> {
        let mut lhs = self.parse_unary(depth)?;
        while let Some(op @ (Token::Star | Token::Slash)) = self.peek() {
            self.next();
            let rhs = self.parse_unary(depth)?;
            lhs = match op {
                Token::Star => lhs * rhs,
                Token::Slash => {
                    if rhs == 0.0 {
                        return Err(CalcError::DivisionByZero);
                    }
                    lhs / rhs
                }
                _ => unreachable!(),
            };
            if !lhs.is_finite() {
                return Err(CalcError::Overflow);
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<f64, CalcError> {
        if depth >= MAX_DEPTH {
            return Err(CalcError::TooDeep);
        }
        match self.peek() {
            Some(Token::Plus) => {
                self.next();
                self.parse_unary(depth + 1)
            }
            Some(Token::Minus) => {
                self.next();
                let value = -self.parse_unary(depth + 1)?;
                if !value.is_finite() {
                    return Err(CalcError::Overflow);
                }
                Ok(value)
            }
            _ => self.parse_primary(depth),
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Result<f64, CalcError> {
        match self.next() {
            Some(Token::Number(value)) => Ok(value),
            Some(Token::LParen) => {
                if depth >= MAX_DEPTH {
                    return Err(CalcError::TooDeep);
                }
                let value = self.parse_expr(depth + 1)?;
                if self.next() != Some(Token::RParen) {
                    return Err(CalcError::InvalidSyntax);
                }
                Ok(value)
            }
            _ => Err(CalcError::InvalidSyntax),
        }
    }
}

fn format_number(value: f64) -> String {
    // Tab feeds this text back into the parser, which expects plain decimals.
    if value == 0.0 {
        return "0".into();
    }
    if value.fract() == 0.0 || value.abs() < 1e-3 || value.abs() >= 1e12 {
        return value.to_string();
    }
    let decimals = (14.0 - value.abs().log10().floor()).clamp(1., 12.) as usize;
    let formatted = format!("{value:.decimals$}");
    formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

pub fn evaluate(expr: &str) -> Result<String, CalcError> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err(CalcError::Empty);
    }
    let tokens = tokenize(trimmed)?;
    if tokens.is_empty() {
        return Err(CalcError::Empty);
    }
    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
    };
    let value = parser.parse_expr(0)?;
    if parser.pos != tokens.len() {
        return Err(CalcError::InvalidSyntax);
    }
    if !value.is_finite() {
        return Err(CalcError::Overflow);
    }
    Ok(format_number(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_prefix_and_evaluates_precedence_and_parentheses() {
        assert_eq!(parse_query("2+2"), None);
        assert_eq!(parse_query("=2+3*4"), Some("2+3*4"));
        assert_eq!(parse_query("  =  (1 + 2) * 3 "), Some("(1 + 2) * 3"));
        assert_eq!(parse_query("="), Some(""));

        for (expr, expected) in [
            ("2+3*4", "14"),
            ("(2+3)*4", "20"),
            ("10 - 3 - 2", "5"),
            ("20 / 4 / 2", "2.5"),
            ("10 / 4", "2.5"),
            (".5 + .25", "0.75"),
            ("5. + 2.5", "7.5"),
            ("0.1 + 0.2", "0.3"),
            ("-5 + 2", "-3"),
            ("-(2 + 3) * -2", "10"),
            ("+4 * (+2.5)", "10"),
            ("-0", "0"),
            ("((1 + 2) * (3 + 4)) / 7", "3"),
            ("6 × 7 ÷ 2 − 1", "20"),
        ] {
            let eval = evaluate(expr).unwrap_or_else(|e| panic!("{expr} failed: {e:?}"));
            assert_eq!(eval, expected, "{expr}");
        }
    }

    #[test]
    fn rejects_invalid_unsafe_or_overflowing_expressions_safely() {
        assert_eq!(evaluate(""), Err(CalcError::Empty));
        assert_eq!(evaluate("   "), Err(CalcError::Empty));
        assert_eq!(evaluate("1 / 0"), Err(CalcError::DivisionByZero));
        assert_eq!(evaluate("5 / (2 - 2)"), Err(CalcError::DivisionByZero));
        assert_eq!(evaluate("2 +"), Err(CalcError::InvalidSyntax));
        assert_eq!(evaluate("(2 + 3"), Err(CalcError::InvalidSyntax));
        assert_eq!(evaluate("2 + 3)"), Err(CalcError::InvalidSyntax));
        assert_eq!(evaluate("2 3"), Err(CalcError::InvalidSyntax));
        assert_eq!(evaluate("."), Err(CalcError::InvalidSyntax));
        assert_eq!(evaluate("1.2.3"), Err(CalcError::InvalidSyntax));
        assert_eq!(evaluate("$(whoami)"), Err(CalcError::InvalidSyntax));
        assert_eq!(evaluate("cmd /c calc"), Err(CalcError::InvalidSyntax));

        let deep = format!("{}1{}", "(".repeat(100), ")".repeat(100));
        assert_eq!(evaluate(&deep), Err(CalcError::TooDeep));

        let long = "1+".repeat(300);
        assert_eq!(evaluate(&long), Err(CalcError::TooLong));

        let huge = format!("{} * {}", "9".repeat(200), "9".repeat(200));
        assert_eq!(evaluate(&huge), Err(CalcError::Overflow));
    }

    #[test]
    fn formats_large_and_small_numbers_cleanly() {
        assert_eq!(format_number(0.0), "0");
        assert_eq!(format_number(-0.0), "0");
        for num in [
            1e16,
            1.5e16,
            1e-12,
            1.23456789e-9,
            10000000000000.5,
            1000000000000.25,
            123456789012345.5,
        ] {
            let output = format_number(num);
            assert_eq!(output, num.to_string());
            assert_eq!(evaluate(&output), Ok(output));
        }
        assert_eq!(format_number(1.0 / 3.0), "0.333333333333");
    }
}
