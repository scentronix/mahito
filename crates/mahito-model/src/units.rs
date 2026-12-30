//! Expressions with units, as they are typed into a dimension: `width / 2 + 3 mm`.
//!
//! Values are centimetres and radians inside. A bare number takes the unit of the place it is
//! written in, so `10` is 10 mm in a millimetre document's length and 10° in an angle.

use std::f64::consts::PI;

/// What a value measures: the power of length it carries, and whether it is an angle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Length,
    Angle,
    Scalar,
}

/// The units lengths are typed and shown in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Units {
    #[default]
    #[serde(rename = "mm")]
    Millimetres,
    #[serde(rename = "cm")]
    Centimetres,
    #[serde(rename = "m")]
    Metres,
    #[serde(rename = "in")]
    Inches,
    #[serde(rename = "ft")]
    Feet,
}

impl Units {
    pub fn symbol(self) -> &'static str {
        match self {
            Units::Millimetres => "mm",
            Units::Centimetres => "cm",
            Units::Metres => "m",
            Units::Inches => "in",
            Units::Feet => "ft",
        }
    }

    pub fn parse(name: &str) -> Option<Units> {
        [Units::Millimetres, Units::Centimetres, Units::Metres, Units::Inches, Units::Feet]
            .into_iter()
            .find(|u| u.symbol() == name)
    }

    /// Centimetres in one of these.
    pub fn scale(self) -> f64 {
        unit(self.symbol()).map_or(1.0, |(_, scale)| scale)
    }

    /// The unit a value of this kind is written with.
    pub fn of(self, kind: Kind) -> &'static str {
        match kind {
            Kind::Length => self.symbol(),
            Kind::Angle => "deg",
            Kind::Scalar => "",
        }
    }

    /// A value as an expression that reads back as the same value.
    pub fn show(self, value: f64, kind: Kind) -> String {
        let (scale, symbol) = match kind {
            Kind::Length => (self.scale(), self.symbol()),
            Kind::Angle => (PI / 180.0, "deg"),
            Kind::Scalar => (1.0, ""),
        };
        let shown = value / scale;
        let rounded = (shown * 1e9).round() / 1e9;
        let text = if (rounded - shown).abs() <= 1e-12 * shown.abs().max(1.0) { rounded } else { shown };
        format!("{text} {symbol}").trim_end().to_owned()
    }
}

/// What a unit measures and how large it is, in centimetres or radians.
pub fn unit(name: &str) -> Option<(Kind, f64)> {
    Some(match name {
        "um" => (Kind::Length, 1e-4),
        "mm" => (Kind::Length, 0.1),
        "cm" => (Kind::Length, 1.0),
        "m" => (Kind::Length, 100.0),
        "in" | "inch" => (Kind::Length, 2.54),
        "ft" => (Kind::Length, 30.48),
        "deg" => (Kind::Angle, PI / 180.0),
        "rad" => (Kind::Angle, 1.0),
        _ => return None,
    })
}

/// A value and its dimension while an expression is worked out.
#[derive(Clone, Copy, Debug)]
struct Value {
    v: f64,
    length: i32,
    angle: bool,
    /// Built from bare numbers alone, so it can still take the unit of where it stands.
    bare: bool,
}

impl Value {
    fn number(v: f64) -> Value {
        Value { v, length: 0, angle: false, bare: true }
    }
}

/// Finds a parameter's value and kind by its name.
pub type Lookup<'a> = dyn FnMut(&str) -> Result<(f64, Kind), String> + 'a;

/// Works out an expression. `lookup` gives a parameter's value and kind.
pub fn evaluate(text: &str, kind: Kind, units: Units, lookup: &mut Lookup<'_>) -> Result<f64, String> {
    let mut parser = Parser { rest: text, text, kind, units, lookup };
    let value = parser.sum()?;
    parser.space();
    if !parser.rest.is_empty() {
        return Err(parser.wrong(&format!("'{}' was not expected", parser.rest)));
    }
    let value = parser.fit(value, kind == Kind::Length, kind == Kind::Angle);
    let fits = match kind {
        Kind::Length => value.length == 1 && !value.angle,
        Kind::Angle => value.length == 0 && value.angle,
        Kind::Scalar => value.length == 0 && !value.angle,
    };
    if !fits {
        let wanted = match kind {
            Kind::Length => "a length",
            Kind::Angle => "an angle",
            Kind::Scalar => "a plain number",
        };
        return Err(format!("'{text}' is not {wanted}."));
    }
    if !value.v.is_finite() {
        return Err(format!("'{text}' has no finite value."));
    }
    Ok(value.v)
}

struct Parser<'a> {
    text: &'a str,
    rest: &'a str,
    kind: Kind,
    units: Units,
    lookup: &'a mut Lookup<'a>,
}

impl Parser<'_> {
    fn wrong(&self, what: &str) -> String {
        format!("In '{}': {what}.", self.text)
    }

    fn space(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn eat(&mut self, symbol: char) -> bool {
        self.space();
        let found = self.rest.starts_with(symbol);
        if found {
            self.rest = &self.rest[symbol.len_utf8()..];
        }
        found
    }

    /// Gives a bare number the unit its neighbour or its place has.
    fn fit(&self, value: Value, length: bool, angle: bool) -> Value {
        if !value.bare || !(length || angle) {
            return value;
        }
        let scale = if length { self.units.scale() } else { PI / 180.0 };
        Value { v: value.v * scale, length: i32::from(length), angle, bare: false }
    }

    fn sum(&mut self) -> Result<Value, String> {
        let mut left = self.product()?;
        loop {
            let sign = if self.eat('+') {
                1.0
            } else if self.eat('-') {
                -1.0
            } else {
                return Ok(left);
            };
            let mut right = self.product()?;
            if left.bare != right.bare {
                left = self.fit(left, right.length == 1, right.angle);
                right = self.fit(right, left.length == 1, left.angle);
            }
            if (left.length, left.angle) != (right.length, right.angle) {
                return Err(self.wrong("the two sides of a + or - measure different things"));
            }
            left = Value { v: left.v + sign * right.v, bare: left.bare && right.bare, ..left };
        }
    }

    fn product(&mut self) -> Result<Value, String> {
        let mut left = self.power()?;
        loop {
            if self.eat('*') {
                let right = self.power()?;
                left = Value {
                    v: left.v * right.v,
                    length: left.length + right.length,
                    angle: left.angle != right.angle,
                    bare: left.bare && right.bare,
                };
            } else if self.eat('/') {
                let right = self.power()?;
                if right.v == 0.0 {
                    return Err(self.wrong("it divides by zero"));
                }
                left = Value {
                    v: left.v / right.v,
                    length: left.length - right.length,
                    angle: left.angle != right.angle,
                    bare: left.bare && right.bare,
                };
            } else {
                return Ok(left);
            }
        }
    }

    fn power(&mut self) -> Result<Value, String> {
        if self.eat('-') {
            let value = self.power()?;
            return Ok(Value { v: -value.v, ..value });
        }
        if self.eat('+') {
            return self.power();
        }
        let base = self.atom()?;
        if !self.eat('^') {
            return Ok(base);
        }
        let power = self.power()?;
        if power.length != 0 || power.angle || power.v.fract() != 0.0 && base.length != 0 {
            return Err(self.wrong("a power must be a whole number"));
        }
        Ok(Value { v: base.v.powf(power.v), length: base.length * power.v as i32, ..base })
    }

    fn word(&mut self) -> &str {
        let end = self
            .rest
            .char_indices()
            .find(|(i, c)| !(c.is_alphabetic() || *c == '_' || *i > 0 && c.is_numeric()))
            .map_or(self.rest.len(), |(i, _)| i);
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        word
    }

    fn atom(&mut self) -> Result<Value, String> {
        self.space();
        if self.eat('(') {
            let value = self.sum()?;
            if !self.eat(')') {
                return Err(self.wrong("a ')' is missing"));
            }
            return self.with_unit(value);
        }
        let first = self.rest.chars().next().ok_or_else(|| self.wrong("it ends too soon"))?;
        if first.is_ascii_digit() || first == '.' {
            let bytes = self.rest.as_bytes();
            let mut end = 0;
            while end < bytes.len()
                && (bytes[end].is_ascii_digit()
                    || bytes[end] == b'.'
                    || matches!(bytes[end], b'e' | b'E')
                        && bytes.get(end + 1).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+'))
                    || matches!(bytes[end], b'-' | b'+') && end > 0 && matches!(bytes[end - 1], b'e' | b'E'))
            {
                end += 1;
            }
            let (digits, rest) = self.rest.split_at(end);
            let number: f64 = digits.parse().map_err(|_| self.wrong(&format!("'{digits}' is not a number")))?;
            self.rest = rest;
            return self.with_unit(Value::number(number));
        }
        if !(first.is_alphabetic() || first == '_') {
            return Err(self.wrong(&format!("'{first}' was not expected")));
        }
        let name = self.word().to_owned();
        if self.eat('(') {
            return self.function(&name);
        }
        if name == "PI" {
            return Ok(Value::number(PI));
        }
        let (v, kind) = (self.lookup)(&name)?;
        Ok(Value { v, length: i32::from(kind == Kind::Length), angle: kind == Kind::Angle, bare: false })
    }

    /// A unit after a number: `10 mm`.
    fn with_unit(&mut self, value: Value) -> Result<Value, String> {
        self.space();
        let before = self.rest;
        let name = self.word().to_owned();
        match unit(&name) {
            Some((kind, scale)) if value.length == 0 && !value.angle => Ok(Value {
                v: value.v * scale,
                length: i32::from(kind == Kind::Length),
                angle: kind == Kind::Angle,
                bare: false,
            }),
            _ if name.is_empty() => Ok(value),
            _ => {
                self.rest = before;
                Err(self.wrong(&format!("'{name}' is not a unit")))
            }
        }
    }

    fn function(&mut self, name: &str) -> Result<Value, String> {
        let mut args = Vec::new();
        loop {
            // Trigonometry reads a bare number as degrees; everything else as its place does.
            args.push(self.sum()?);
            if self.eat(')') {
                break;
            }
            if !self.eat(',') && !self.eat(';') {
                return Err(self.wrong("a ')' is missing"));
            }
        }
        let count = |n: usize| {
            if args.len() == n { Ok(()) } else { Err(self.wrong(&format!("{name} takes {n} value(s)"))) }
        };
        let plain = |v: f64| Ok(Value { v, length: 0, angle: false, bare: false });
        let turn = |v: f64| Ok(Value { v, length: 0, angle: true, bare: false });
        match name {
            "sin" | "cos" | "tan" => {
                count(1)?;
                let a = self.fit(args[0], false, true);
                if !a.angle {
                    return Err(self.wrong(&format!("{name} takes an angle")));
                }
                plain(match name {
                    "sin" => a.v.sin(),
                    "cos" => a.v.cos(),
                    _ => a.v.tan(),
                })
            }
            "asin" => count(1).and_then(|()| turn(args[0].v.asin())),
            "acos" => count(1).and_then(|()| turn(args[0].v.acos())),
            "atan" => count(1).and_then(|()| turn(args[0].v.atan())),
            "sqrt" => {
                count(1)?;
                if args[0].length % 2 != 0 {
                    return Err(self.wrong("the square root of a length is not a length"));
                }
                Ok(Value { v: args[0].v.sqrt(), length: args[0].length / 2, ..args[0] })
            }
            "abs" => count(1).map(|()| Value { v: args[0].v.abs(), ..args[0] }),
            // Rounded in the units they are typed in.
            "round" | "floor" | "ceil" => {
                count(1)?;
                let a = self.fit(args[0], self.kind == Kind::Length, self.kind == Kind::Angle);
                let scale = match (a.length, a.angle) {
                    (1, _) => self.units.scale(),
                    (_, true) => PI / 180.0,
                    _ => 1.0,
                };
                let shown = a.v / scale;
                let v = match name {
                    "round" => shown.round(),
                    "floor" => shown.floor(),
                    _ => shown.ceil(),
                };
                Ok(Value { v: v * scale, ..a })
            }
            "min" | "max" => {
                let place = args.iter().copied().find(|a| !a.bare).unwrap_or(args[0]);
                let args: Vec<Value> = args.iter().map(|a| self.fit(*a, place.length == 1, place.angle)).collect();
                if args.iter().any(|a| (a.length, a.angle) != (args[0].length, args[0].angle)) {
                    return Err(self.wrong(&format!("the values of {name} measure different things")));
                }
                let pick = if name == "min" { f64::min } else { f64::max };
                Ok(Value { v: args.iter().map(|a| a.v).fold(args[0].v, pick), ..args[0] })
            }
            _ => Err(self.wrong(&format!("there is no function '{name}'"))),
        }
    }
}

/// Words that cannot name a parameter: units, constants and functions. The list is Fusion's, so
/// that a document's parameters keep their names there.
const RESERVED: &str = "c f g l m r s A C E F H J K N R S T V W mm cm dm km nm um mi mil in inch ft foot yd yard micron \
    meter deg degree rad radian grad sr PI sin cos tan sinh cosh tanh asin acos atan asinh acosh atanh abs sqrt sign exp \
    ln log pow floor ceil round max min random if and or not kg mg gram lbmass slug hr hour ms Pa kPa MPa psi ksi bar Hz \
    kHz ohm Wb lx lm cd BTU btu hp rpm gal ml erg maxwell gauss Gauss oersted ampere volt watt joule newton pascal hertz \
    kelvin celsius";

/// Why a name cannot be a parameter's, if it cannot.
pub fn name_problem(name: &str) -> Option<String> {
    let letters = name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    if !letters {
        Some(format!("'{name}' cannot name a parameter: use letters, digits and underscores."))
    } else if RESERVED.split_whitespace().any(|word| word == name) {
        Some(format!("'{name}' cannot name a parameter: it is a unit, a constant or a function in expressions."))
    } else {
        None
    }
}

/// The parameter names an expression uses.
pub fn names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    let mut after_number = false;
    while let Some((start, c)) = chars.next() {
        if c.is_alphabetic() || c == '_' {
            let mut end = start + c.len_utf8();
            while let Some(&(i, c)) = chars.peek() {
                if !(c.is_alphanumeric() || c == '_') {
                    break;
                }
                end = i + c.len_utf8();
                chars.next();
            }
            let word = &text[start..end];
            let call = text[end..].trim_start().starts_with('(');
            if !(call || word == "PI" || after_number && unit(word).is_some()) && !out.iter().any(|n| n == word) {
                out.push(word.to_owned());
            }
            after_number = false;
        } else if !c.is_whitespace() {
            after_number = c.is_ascii_digit() || c == '.' || c == ')';
        }
    }
    out
}

/// The expression with a parameter's name changed.
pub fn renamed(text: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    for c in text.chars().chain([' ']) {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            out.push_str(if word == from { to } else { &word });
            word.clear();
            out.push(c);
        }
    }
    out.pop();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(text: &str, kind: Kind) -> Result<f64, String> {
        evaluate(text, kind, Units::Millimetres, &mut |name| match name {
            "width" => Ok((4.0, Kind::Length)),
            "count" => Ok((3.0, Kind::Scalar)),
            "lean" => Ok((PI / 6.0, Kind::Angle)),
            _ => Err(format!("There is no parameter '{name}'.")),
        })
    }

    #[test]
    fn lengths_angles_and_numbers() {
        let cases = [
            ("10 mm", Kind::Length, 1.0),
            ("10", Kind::Length, 1.0),
            ("1 in + 2", Kind::Length, 2.74),
            ("width / 2 + 3 mm", Kind::Length, 2.3),
            ("(width - 10 mm) / (count - 1)", Kind::Length, 1.5),
            ("-width * 2", Kind::Length, -8.0),
            ("sqrt(width ^ 2 + (30 mm) ^ 2)", Kind::Length, 5.0),
            ("width * sin(30 deg)", Kind::Length, 2.0),
            ("width * sin(lean)", Kind::Length, 2.0),
            ("max(1 mm, 2, width)", Kind::Length, 4.0),
            ("90", Kind::Angle, PI / 2.0),
            ("PI / 2 * 1 rad", Kind::Angle, PI / 2.0),
            ("count * 2", Kind::Scalar, 6.0),
            ("width / 1 cm", Kind::Scalar, 4.0),
            ("round(12.4 mm)", Kind::Length, 1.2),
            ("1.5e1 mm", Kind::Length, 1.5),
        ];
        for (text, kind, wanted) in cases {
            let got = eval(text, kind).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert!((got - wanted).abs() < 1e-12, "{text}: {got}");
        }
    }

    #[test]
    fn mistakes_say_what_is_wrong() {
        for (text, kind, wanted) in [
            ("width * width", Kind::Length, "not a length"),
            ("width + 30 deg", Kind::Length, "different things"),
            ("heigth", Kind::Length, "no parameter 'heigth'"),
            ("10 parsec", Kind::Length, "not a unit"),
            ("(1 + 2", Kind::Scalar, "')' is missing"),
            ("1 / 0", Kind::Scalar, "divides by zero"),
            ("", Kind::Length, "ends too soon"),
        ] {
            let error = eval(text, kind).unwrap_err();
            assert!(error.contains(wanted), "{text}: {error}");
        }
    }

    #[test]
    fn values_print_as_expressions() {
        assert_eq!(Units::Millimetres.show(1.0, Kind::Length), "10 mm");
        assert_eq!(Units::Inches.show(2.54, Kind::Length), "1 in");
        assert_eq!(Units::Millimetres.show(PI / 6.0, Kind::Angle), "30 deg");
        assert_eq!(names("width / 2 + max(d1, 3 mm) * sin(lean)"), ["width", "d1", "lean"]);
        assert_eq!(renamed("d1 + d10", "d1", "height"), "height + d10");
    }

    #[test]
    fn units_and_functions_name_no_parameter() {
        for name in ["r", "mm", "sin", "PI", "2x", "a-b", ""] {
            assert!(name_problem(name).is_some(), "{name}");
        }
        for name in ["w", "d1", "_x", "größe", "wall_mm"] {
            assert_eq!(name_problem(name), None);
        }
    }
}
