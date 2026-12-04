//! A small calculator for the Spotlight box: `12*(3+4)`, `sqrt(2)^3`, `200*10%`.
//!
//! Numbers use a point for the decimals. `^` binds tighter than a unary minus and groups to the
//! right (`-2^2` is -4, `2^3^2` is 512); `%` after a number divides it by 100; `mod` is the
//! remainder. Angles are in radians.

/// The value of `input` if it is a calculation: a lone number or constant is not (it would
/// only echo what was typed), and neither is anything that does not parse or has no finite
/// result (`1/0`).
pub fn eval(input: &str) -> Option<f64> {
    let tokens = tokenize(input)?;
    let mut parser = Parser {
        tokens: &tokens,
        at: 0,
        operations: 0,
    };
    let value = parser.expression()?;
    if parser.at != tokens.len() || parser.operations == 0 || !value.is_finite() {
        return None;
    }
    Some(value)
}

/// The number as it is shown and copied: at most ten significant digits, no trailing zeros,
/// and an exponent only for the very large and the very small.
pub fn format(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let magnitude = value.abs();
    if !(1e-6..1e15).contains(&magnitude) {
        let text = format!("{value:.9e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let mantissa = trim_zeros(mantissa);
        return format!("{mantissa}e{exponent}");
    }
    // Digits before the point decide how many may follow it.
    let before = magnitude.log10().floor() as i32 + 1;
    let decimals = (10 - before).clamp(0, 15) as usize;
    trim_zeros(&format!("{value:.decimals$}"))
}

fn trim_zeros(text: &str) -> String {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text.to_string()
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Name(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    Open,
    Close,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = input.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            c if c.is_whitespace() => i += 1,
            '0'..='9' | '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let text: String = chars[start..i].iter().collect();
                tokens.push(Token::Number(text.parse().ok()?));
            }
            c if c.is_alphabetic() => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let name: String = chars[start..i].iter().collect();
                tokens.push(Token::Name(name.to_lowercase()));
            }
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' | '\u{2212}' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' | '\u{00D7}' => {
                tokens.push(Token::Star);
                i += 1;
            }
            '/' | '\u{00F7}' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            '^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            '%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            '(' => {
                tokens.push(Token::Open);
                i += 1;
            }
            ')' => {
                tokens.push(Token::Close);
                i += 1;
            }
            _ => return None,
        }
    }
    (!tokens.is_empty()).then_some(tokens)
}

struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    /// Operators and function calls met: none means the input was a lone number.
    operations: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn take(&mut self, token: &Token) -> bool {
        if self.peek() == Some(token) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn word(&self, name: &str) -> bool {
        matches!(self.peek(), Some(Token::Name(n)) if n == name)
    }

    /// `+` and `-`.
    fn expression(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        loop {
            if self.take(&Token::Plus) {
                self.operations += 1;
                value += self.term()?;
            } else if self.take(&Token::Minus) {
                self.operations += 1;
                value -= self.term()?;
            } else {
                return Some(value);
            }
        }
    }

    /// `*`, `/` and `mod`.
    fn term(&mut self) -> Option<f64> {
        let mut value = self.unary()?;
        loop {
            if self.take(&Token::Star) {
                self.operations += 1;
                value *= self.unary()?;
            } else if self.take(&Token::Slash) {
                self.operations += 1;
                value /= self.unary()?;
            } else if self.word("mod") {
                self.at += 1;
                self.operations += 1;
                value %= self.unary()?;
            } else {
                return Some(value);
            }
        }
    }

    /// A sign in front of a power: `-2^2` is `-(2^2)`.
    fn unary(&mut self) -> Option<f64> {
        if self.take(&Token::Minus) {
            self.operations += 1;
            return Some(-self.unary()?);
        }
        if self.take(&Token::Plus) {
            return self.unary();
        }
        self.power()
    }

    /// `^`, grouping to the right.
    fn power(&mut self) -> Option<f64> {
        let base = self.postfix()?;
        if self.take(&Token::Caret) {
            self.operations += 1;
            // The exponent may carry a sign of its own: `2^-1`.
            let exponent = self.unary()?;
            return Some(base.powf(exponent));
        }
        Some(base)
    }

    /// `50%`.
    fn postfix(&mut self) -> Option<f64> {
        let mut value = self.atom()?;
        while self.take(&Token::Percent) {
            self.operations += 1;
            value /= 100.0;
        }
        Some(value)
    }

    fn atom(&mut self) -> Option<f64> {
        match self.tokens.get(self.at)?.clone() {
            Token::Number(n) => {
                self.at += 1;
                Some(n)
            }
            Token::Open => {
                self.at += 1;
                let value = self.expression()?;
                self.take(&Token::Close).then_some(value)
            }
            Token::Name(name) => {
                self.at += 1;
                if let Some(constant) = constant(&name) {
                    return Some(constant);
                }
                // A function: its argument is in parentheses.
                if !self.take(&Token::Open) {
                    return None;
                }
                let argument = self.expression()?;
                if !self.take(&Token::Close) {
                    return None;
                }
                self.operations += 1;
                function(&name, argument)
            }
            _ => None,
        }
    }
}

fn constant(name: &str) -> Option<f64> {
    match name {
        "pi" => Some(std::f64::consts::PI),
        "e" => Some(std::f64::consts::E),
        _ => None,
    }
}

fn function(name: &str, x: f64) -> Option<f64> {
    Some(match name {
        "sqrt" => x.sqrt(),
        "cbrt" => x.cbrt(),
        "abs" => x.abs(),
        "sin" => x.sin(),
        "cos" => x.cos(),
        "tan" => x.tan(),
        "asin" => x.asin(),
        "acos" => x.acos(),
        "atan" => x.atan(),
        "ln" => x.ln(),
        "log" | "log10" => x.log10(),
        "log2" => x.log2(),
        "exp" => x.exp(),
        "floor" => x.floor(),
        "ceil" => x.ceil(),
        "round" => x.round(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calc(input: &str) -> Option<String> {
        eval(input).map(format)
    }

    #[test]
    fn plain_arithmetic_with_the_usual_precedence() {
        assert_eq!(calc("1+2*3").as_deref(), Some("7"));
        assert_eq!(calc("(1+2)*3").as_deref(), Some("9"));
        assert_eq!(calc("10/4").as_deref(), Some("2.5"));
        assert_eq!(calc("10 - 4 - 3").as_deref(), Some("3"));
        assert_eq!(calc(" 12 * ( 3 + 4 ) ").as_deref(), Some("84"));
    }

    #[test]
    fn other_ways_to_write_the_operators() {
        assert_eq!(calc("6\u{00D7}7").as_deref(), Some("42"));
        assert_eq!(calc("84\u{00F7}2").as_deref(), Some("42"));
        assert_eq!(calc("50\u{2212}8").as_deref(), Some("42"));
    }

    #[test]
    fn powers_group_to_the_right_and_bind_tighter_than_a_minus() {
        assert_eq!(calc("2^3^2").as_deref(), Some("512"));
        assert_eq!(calc("-2^2").as_deref(), Some("-4"));
        assert_eq!(calc("2^-1").as_deref(), Some("0.5"));
        assert_eq!(calc("(-2)^2").as_deref(), Some("4"));
    }

    #[test]
    fn unary_signs() {
        assert_eq!(calc("-3+5").as_deref(), Some("2"));
        assert_eq!(calc("3*-2").as_deref(), Some("-6"));
        assert_eq!(calc("--4+1").as_deref(), Some("5"));
        assert_eq!(calc("+4*2").as_deref(), Some("8"));
    }

    #[test]
    fn percent_and_remainder() {
        assert_eq!(calc("200*10%").as_deref(), Some("20"));
        assert_eq!(calc("50%+1").as_deref(), Some("1.5"));
        assert_eq!(calc("17 mod 5").as_deref(), Some("2"));
    }

    #[test]
    fn functions_and_constants() {
        assert_eq!(calc("sqrt(16)+1").as_deref(), Some("5"));
        assert_eq!(calc("sqrt(2)^2").as_deref(), Some("2"));
        assert_eq!(calc("2*pi").as_deref(), Some("6.283185307"));
        assert_eq!(calc("ln(e)+0").as_deref(), Some("1"));
        assert_eq!(calc("log(1000)+0").as_deref(), Some("3"));
        assert_eq!(calc("ABS(-3)+0").as_deref(), Some("3"));
        assert_eq!(calc("round(2.5)+0").as_deref(), Some("3"));
        assert_eq!(calc("sin(0)+cos(0)").as_deref(), Some("1"));
    }

    #[test]
    fn a_function_alone_is_a_calculation_but_a_number_is_not() {
        assert_eq!(calc("sqrt(9)").as_deref(), Some("3"));
        assert_eq!(calc("42"), None);
        assert_eq!(calc("3.14"), None);
        assert_eq!(calc("pi"), None);
        assert_eq!(calc("(7)"), None);
    }

    #[test]
    fn nonsense_is_not_a_calculation() {
        for input in [
            "",
            "   ",
            "+",
            "1+",
            "(1+2",
            "1+2)",
            "1 2",
            "foo(2)",
            "2+bar",
            "1..2",
            "sqrt",
            "sqrt 4",
            "firefox",
            "5 km in mi",
            "1,5+1",
        ] {
            assert_eq!(calc(input), None, "{input:?}");
        }
    }

    #[test]
    fn no_result_without_a_finite_value() {
        assert_eq!(calc("1/0"), None);
        assert_eq!(calc("0/0"), None);
        assert_eq!(calc("sqrt(-1)"), None);
        assert_eq!(calc("ln(0)"), None);
        assert_eq!(calc("10^1000"), None);
    }

    #[test]
    fn numbers_show_at_most_ten_digits_without_rounding_noise() {
        assert_eq!(format(0.1 + 0.2), "0.3");
        assert_eq!(format(1.0 / 3.0), "0.3333333333");
        assert_eq!(format(100.0 / 3.0), "33.33333333");
        assert_eq!(format(-2.50), "-2.5");
        assert_eq!(format(0.0), "0");
        assert_eq!(format(1234567.0), "1234567");
        assert_eq!(format(123456789012.0), "123456789012");
    }

    #[test]
    fn very_large_and_very_small_numbers_use_an_exponent() {
        assert_eq!(format(1e15), "1e15");
        assert_eq!(format(1.5e20), "1.5e20");
        assert_eq!(format(2.5e-8), "2.5e-8");
        assert_eq!(format(-1e-7), "-1e-7");
    }
}
