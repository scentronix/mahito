//! Expressions with units, as they are typed into a dimension: `width / 2 + 3 mm`.
//!
//! Values are centimetres and radians inside. A bare number takes the unit of the place it is
//! written in, so `10` is 10 mm in a millimetre document's length and 10° in an angle.

use std::f64::consts::PI;

/// What a value measures.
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
        "micron" => (Kind::Length, 1e-4),
        "mm" => (Kind::Length, 0.1),
        "cm" => (Kind::Length, 1.0),
        "dm" => (Kind::Length, 10.0),
        "m" | "meter" => (Kind::Length, 100.0),
        "km" => (Kind::Length, 1e5),
        "mil" => (Kind::Length, 2.54e-3),
        "in" | "inch" => (Kind::Length, 2.54),
        "ft" | "foot" => (Kind::Length, 30.48),
        "yd" | "yard" => (Kind::Length, 91.44),
        "deg" | "degree" => (Kind::Angle, PI / 180.0),
        "rad" | "radian" => (Kind::Angle, 1.0),
        "grad" => (Kind::Angle, PI / 200.0),
        _ => return None,
    })
}

/// A value and its dimension while an expression is worked out.
#[derive(Clone, Copy, Debug)]
struct Value {
    v: f64,
    /// The power of length it carries.
    length: i32,
    angle: bool,
    /// How large the unit is that it was written in: what rounding is done in.
    scale: f64,
    /// A parameter that is a plain number, on its own. It stays one, where the result of a
    /// calculation takes the unit of the place it stands in. That is how Fusion has it.
    named: bool,
}

impl Value {
    fn number(v: f64) -> Value {
        Value { v, length: 0, angle: false, scale: 1.0, named: false }
    }

    fn unit(kind: Kind, scale: f64) -> Value {
        Value { v: scale, length: i32::from(kind == Kind::Length), angle: kind == Kind::Angle, scale, named: false }
    }

    fn plain(&self) -> bool {
        self.length == 0 && !self.angle
    }

    fn alike(&self, other: &Value) -> bool {
        (self.length, self.angle) == (other.length, other.angle)
    }

    /// The result of a calculation with this dimension.
    fn made(v: f64, length: i32, angle: bool, scale: f64) -> Value {
        let plain = length == 0 && !angle;
        Value { v, length, angle, scale: if plain { 1.0 } else { scale }, named: false }
    }

    fn power(self, n: f64) -> Value {
        Value::made(self.v.powf(n), (f64::from(self.length) * n).round() as i32, self.angle, self.scale.powf(n))
    }
}

/// Finds a parameter's value and kind by its name.
pub type Lookup<'a> = dyn FnMut(&str) -> Result<(f64, Kind), String> + 'a;

/// Works out an expression. `lookup` gives a parameter's value and kind.
pub fn evaluate(text: &str, kind: Kind, units: Units, lookup: &mut Lookup<'_>) -> Result<f64, String> {
    let mut parser = Parser { rest: text, text, units, lookup };
    let value = parser.compared()?;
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

    /// Gives a plain number the unit its neighbour or its place has.
    fn fit(&self, value: Value, length: bool, angle: bool) -> Value {
        if !value.plain() || value.named || !(length || angle) {
            return value;
        }
        let scale = if length { self.units.scale() } else { PI / 180.0 };
        Value { v: value.v * scale, length: i32::from(length), angle, scale, named: false }
    }

    /// Two values of one dimension, or else what is `wrong`.
    fn pair(&self, a: Value, b: Value, wrong: &str) -> Result<(Value, Value), String> {
        let (a, b) = (self.fit(a, b.length == 1, b.angle), self.fit(b, a.length == 1, a.angle));
        if a.alike(&b) { Ok((a, b)) } else { Err(self.wrong(&format!("the {wrong} measure different things"))) }
    }

    /// A sum, or two of them compared, which is 1 if it holds and 0 if not.
    fn compared(&mut self) -> Result<Value, String> {
        let left = self.sum()?;
        self.space();
        let Some(sign) = ["==", "<=", ">=", "<", ">"].into_iter().find(|sign| self.rest.starts_with(sign)) else {
            return Ok(left);
        };
        self.rest = &self.rest[sign.len()..];
        let right = self.sum()?;
        let (a, b) = self.pair(left, right, &format!("two sides of {sign}"))?;
        let holds = match sign {
            "==" => a.v == b.v,
            "<=" => a.v <= b.v,
            ">=" => a.v >= b.v,
            "<" => a.v < b.v,
            _ => a.v > b.v,
        };
        Ok(Value::number(f64::from(u8::from(holds))))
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
            let right = self.product()?;
            let (a, b) = self.pair(left, right, "two sides of a + or -")?;
            left = Value::made(a.v + sign * b.v, a.length, a.angle, a.scale);
        }
    }

    fn product(&mut self) -> Result<Value, String> {
        let mut left = self.power()?;
        loop {
            if self.eat('*') {
                let right = self.power()?;
                let (length, angle) = (left.length + right.length, left.angle != right.angle);
                left = Value::made(left.v * right.v, length, angle, left.scale * right.scale);
            } else if self.eat('/') {
                let right = self.power()?;
                if right.v == 0.0 {
                    return Err(self.wrong("it divides by zero"));
                }
                let (length, angle) = (left.length - right.length, left.angle != right.angle);
                left = Value::made(left.v / right.v, length, angle, left.scale / right.scale);
            } else if self.eat('%') {
                let right = self.power()?;
                if !left.alike(&right) || right.v == 0.0 {
                    return Err(self.wrong("the two sides of a % have to measure the same, and the second is not zero"));
                }
                left = Value::made(left.v % right.v, left.length, left.angle, left.scale);
            } else {
                return Ok(left);
            }
        }
    }

    /// A sign goes with the number it is before, ahead of a power: `-2 ^ 2` is 4.
    fn power(&mut self) -> Result<Value, String> {
        let base = self.signed()?;
        if !self.eat('^') {
            return Ok(base);
        }
        let power = self.power()?;
        self.raised(base, power)
    }

    fn raised(&self, base: Value, power: Value) -> Result<Value, String> {
        if !power.plain() || power.v.fract() != 0.0 && !base.plain() {
            return Err(self.wrong("a power must be a whole number"));
        }
        Ok(base.power(power.v))
    }

    fn signed(&mut self) -> Result<Value, String> {
        if self.eat('-') {
            let value = self.signed()?;
            return Ok(Value { v: -value.v, named: false, ..value });
        }
        if self.eat('+') {
            return self.signed();
        }
        self.atom()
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
            let value = self.compared()?;
            if !self.eat(')') {
                return Err(self.wrong("a ')' is missing"));
            }
            return Ok(Value { named: false, ..value });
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
            return self.with_unit(number);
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
        if let Some((kind, scale)) = unit(&name) {
            return Ok(Value::unit(kind, scale));
        }
        let (v, kind) = (self.lookup)(&name)?;
        let scale = match kind {
            Kind::Length => self.units.scale(),
            Kind::Angle => PI / 180.0,
            Kind::Scalar => 1.0,
        };
        Ok(Value { v, named: kind == Kind::Scalar, ..Value::unit(kind, scale) })
    }

    /// A unit after a number: `10 mm`. A power there is the unit's: `10 mm^2` are ten of them.
    fn with_unit(&mut self, number: f64) -> Result<Value, String> {
        self.space();
        let before = self.rest;
        let name = self.word().to_owned();
        if name.is_empty() {
            return Ok(Value::number(number));
        }
        let Some((kind, scale)) = unit(&name) else {
            self.rest = before;
            return Err(self.wrong(&format!("'{name}' is not a unit")));
        };
        let mut of = Value::unit(kind, scale);
        if self.eat('^') {
            let power = self.signed()?;
            of = self.raised(of, power)?;
        }
        Ok(Value { v: number * of.v, ..of })
    }

    fn function(&mut self, name: &str) -> Result<Value, String> {
        let mut args = Vec::new();
        loop {
            args.push(self.compared()?);
            if self.eat(')') {
                break;
            }
            if self.eat(',') {
                return Err(self.wrong("the values of a function are separated by ';'"));
            }
            if !self.eat(';') {
                return Err(self.wrong("a ')' is missing"));
            }
        }
        let wanted = match name {
            "min" | "max" | "pow" => 2,
            "if" => 3,
            "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sqrt" | "abs" | "exp" | "ln" | "log" | "round"
            | "floor" | "ceil" | "not" => 1,
            _ => return Err(self.wrong(&format!("there is no function '{name}'"))),
        };
        if args.len() != wanted {
            return Err(self.wrong(&format!("{name} takes {wanted} value(s)")));
        }
        let a = args[0];
        let of_number = |f: fn(f64) -> f64| {
            if a.plain() { Ok(f(a.v)) } else { Err(self.wrong(&format!("{name} takes a plain number"))) }
        };
        let turn = |v: f64| Value::made(v, 0, true, PI / 180.0);
        Ok(match name {
            "sin" | "cos" | "tan" => {
                // A plain number is taken as degrees here, wherever it stands.
                let a = self.fit(a, false, true);
                if !a.angle || a.length != 0 {
                    return Err(self.wrong(&format!("{name} takes an angle")));
                }
                Value::number(match name {
                    "sin" => a.v.sin(),
                    "cos" => a.v.cos(),
                    _ => a.v.tan(),
                })
            }
            "asin" => turn(of_number(f64::asin)?),
            "acos" => turn(of_number(f64::acos)?),
            "atan" => turn(of_number(f64::atan)?),
            "exp" => Value::number(of_number(f64::exp)?),
            "ln" => Value::number(of_number(f64::ln)?),
            "log" => Value::number(of_number(f64::log10)?),
            "not" => Value::number(of_number(|v| f64::from(u8::from(v == 0.0)))?),
            "sqrt" if a.length % 2 != 0 => {
                return Err(self.wrong("the square root of a length is not a length"));
            }
            "sqrt" => Value::made(a.v.sqrt(), a.length / 2, a.angle, a.scale.sqrt()),
            "pow" => self.raised(a, args[1])?,
            "abs" => Value { v: a.v.abs(), named: false, ..a },
            // In the unit it is written in.
            "round" => Value { v: (a.v / a.scale).round() * a.scale, named: false, ..a },
            "floor" => Value { v: (a.v / a.scale).floor() * a.scale, named: false, ..a },
            "ceil" => Value { v: (a.v / a.scale).ceil() * a.scale, named: false, ..a },
            "if" => {
                let chosen = if of_number(|v| v)? == 0.0 { args[2] } else { args[1] };
                Value { named: false, ..chosen }
            }
            _ => {
                let (a, b) = self.pair(a, args[1], &format!("values of {name}"))?;
                Value { v: if name == "min" { a.v.min(b.v) } else { a.v.max(b.v) }, named: false, ..a }
            }
        })
    }
}

/// Words that cannot name a parameter: units, constants and functions. The lists are Fusion's, so
/// that a document's parameters keep their names there.
const RESERVED: &str = "C E F R c f r PI abs acos acosh ampere amps and asin asinh atan atanh bar calorie candela ceil \
    celsius centimeter centipoise cos cosh coulomb decimeter degree dyne exp farad floor ft gallon gauss Gauss grad Grad \
    gram henry hertz horsepower if inHg joule kelvin kilogram kilometer lbforce lbmass liter ln log lumen lux max maxwell \
    meter micrometer micron milligram milliliter millimeter mmHg mole nanometer newton not oersted or ounceforce \
    ouncemass pascal percent pint poise pow psf pt quart radian random rankine round second siemens sign sin sinh sqrt \
    tan tanh tesla volt watt weber";
/// Those that are taken in capitals as well.
const RESERVED_ANYHOW: &str =
    "acre atm btu cfm cis cmh cup deg dol erg foot gal hour hp hr in inch ksi mi mil mile min psi qt rad slug yard yd";
/// The units that take a prefix, and the prefixes.
const RESERVED_UNITS: &str = "g l m s A H J K N S T V W cd sr lm lx Hz Pa Wb ohm bar rpm";
const PREFIXES: &str = "acdfhkmnpEGMPT";

fn reserved(name: &str) -> bool {
    let among = |list: &str, name: &str| list.split_whitespace().any(|word| word == name);
    let base = name.strip_prefix(|c| PREFIXES.contains(c)).unwrap_or(name);
    among(RESERVED, name)
        || among(RESERVED_ANYHOW, &name.to_ascii_lowercase())
        || among(RESERVED_UNITS, name)
        || among(RESERVED_UNITS, base)
}

/// Why a name cannot be a parameter's, if it cannot.
pub fn name_problem(name: &str) -> Option<String> {
    let letters = name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    if !letters {
        Some(format!("'{name}' cannot name a parameter: use letters, digits and underscores."))
    } else if reserved(name) {
        Some(format!("'{name}' cannot name a parameter: it is a unit, a constant or a function in expressions."))
    } else {
        None
    }
}

/// The parameter names an expression uses: every word that is looked up when it is worked out. That
/// takes in one that could not name a parameter now, but does in an older document.
pub fn names(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_alphanumeric() || c == '_') {
        let word = &rest[start..];
        let end = word.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(word.len());
        rest = &word[end..];
        // A number may have its unit right behind it, or an exponent: `1e3mm`.
        let number = word.starts_with(|c: char| c.is_ascii_digit());
        let call = rest.trim_start().starts_with('(');
        let word = &word[..end];
        let known = word == "PI" || unit(word).is_some();
        if !(number || call || known || out.iter().any(|n| n == word)) {
            out.push(word.to_owned());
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
            ("max(1 mm; width)", Kind::Length, 4.0),
            ("90", Kind::Angle, PI / 2.0),
            ("PI / 2 * 1 rad", Kind::Angle, PI / 2.0),
            ("count * 2", Kind::Scalar, 6.0),
            ("width / 1 cm", Kind::Scalar, 4.0),
            ("round(12.4 mm)", Kind::Length, 1.2),
            // What follows is how Fusion reads them.
            ("floor(2.54 cm + 1 mm)", Kind::Length, 2.0),
            ("floor(1 mm + 2.54 cm)", Kind::Length, 2.6),
            ("round(10 / 3) * 5 mm", Kind::Length, 1.5),
            ("10 mm / 2 mm", Kind::Length, 0.5),
            ("count * 2", Kind::Length, 0.6),
            ("sin(30)", Kind::Length, 0.05),
            ("5 mm ^ 2 / 5 mm", Kind::Length, 0.1),
            ("(5 mm) ^ 2 / 5 mm", Kind::Length, 0.5),
            ("-2 ^ 2", Kind::Scalar, 4.0),
            ("2 * mm", Kind::Length, 0.2),
            ("25 mm % 10 mm", Kind::Length, 0.5),
            ("if(count > 2; width; 1)", Kind::Length, 4.0),
            ("pow(width; 2) / 1 cm", Kind::Length, 16.0),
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
            ("count", Kind::Length, "not a length"),
            ("count + 1 mm", Kind::Length, "different things"),
            ("(2 + 3) mm", Kind::Length, "not expected"),
            ("max(1 mm, 2 mm)", Kind::Length, "separated by ';'"),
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
        assert_eq!(names("1.5e1mm + 2 * mm + PI * 3deg + b2"), ["b2"]);
        assert_eq!(names("width / 2 + max(d1; 3 mm) * sin(lean)"), ["width", "d1", "lean"]);
        // `cup` is a unit in Fusion, so no new parameter is called that, but an old one may be.
        assert_eq!(names("cup + 2 mm"), ["cup"]);
        assert_eq!(renamed("d1 + d10", "d1", "height"), "height + d10");
    }

    #[test]
    fn units_and_functions_name_no_parameter() {
        for name in ["r", "mm", "dA", "PSI", "Mohm", "sin", "PI", "2x", "a-b", ""] {
            assert!(name_problem(name).is_some(), "{name}");
        }
        for name in ["w", "d1", "_x", "größe", "wall_mm", "um", "Max", "ps1"] {
            assert_eq!(name_problem(name), None);
        }
    }
}
