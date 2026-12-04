//! Unit conversion for the Spotlight box: `5 km in mi`, `30 c to f`, `2 gb as mb`.
//!
//! `kb`, `mb`, `gb` and `tb` are the decimal units (1000), `kib`, `mib`, `gib` and `tib` the
//! binary ones (1024).

use super::calc;

/// What a unit measures. Only units of one kind convert into each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Length,
    Mass,
    Time,
    Data,
    Volume,
    Area,
    Speed,
    Temperature,
}

/// How to get from the unit to the base unit of its kind: `base = value * factor + offset`.
/// (Only temperatures have an offset.)
struct Unit {
    kind: Kind,
    /// Written as in the box, lower case, and with its other names.
    names: &'static [&'static str],
    factor: f64,
    offset: f64,
}

const fn unit(kind: Kind, names: &'static [&'static str], factor: f64) -> Unit {
    Unit {
        kind,
        names,
        factor,
        offset: 0.0,
    }
}

// The base units are the metre, gram, second, byte, litre, square metre, metre per second and
// kelvin.
const UNITS: &[Unit] = &[
    unit(
        Kind::Length,
        &[
            "mm",
            "millimeter",
            "millimeters",
            "millimetre",
            "millimetres",
        ],
        0.001,
    ),
    unit(
        Kind::Length,
        &[
            "cm",
            "centimeter",
            "centimeters",
            "centimetre",
            "centimetres",
        ],
        0.01,
    ),
    unit(
        Kind::Length,
        &["m", "meter", "meters", "metre", "metres"],
        1.0,
    ),
    unit(
        Kind::Length,
        &["km", "kilometer", "kilometers", "kilometre", "kilometres"],
        1000.0,
    ),
    unit(Kind::Length, &["in", "inch", "inches"], 0.0254),
    unit(Kind::Length, &["ft", "foot", "feet"], 0.3048),
    unit(Kind::Length, &["yd", "yard", "yards"], 0.9144),
    unit(Kind::Length, &["mi", "mile", "miles"], 1609.344),
    unit(
        Kind::Length,
        &["nmi", "nauticalmile", "nauticalmiles"],
        1852.0,
    ),
    unit(Kind::Mass, &["mg", "milligram", "milligrams"], 0.001),
    unit(Kind::Mass, &["g", "gram", "grams"], 1.0),
    unit(
        Kind::Mass,
        &["kg", "kilogram", "kilograms", "kilo", "kilos"],
        1000.0,
    ),
    unit(Kind::Mass, &["t", "tonne", "tonnes"], 1_000_000.0),
    unit(Kind::Mass, &["oz", "ounce", "ounces"], 28.349_523_125),
    unit(Kind::Mass, &["lb", "lbs", "pound", "pounds"], 453.592_37),
    unit(Kind::Time, &["ms", "millisecond", "milliseconds"], 0.001),
    unit(Kind::Time, &["s", "sec", "second", "seconds"], 1.0),
    unit(Kind::Time, &["min", "minute", "minutes"], 60.0),
    unit(Kind::Time, &["h", "hr", "hour", "hours"], 3600.0),
    unit(Kind::Time, &["d", "day", "days"], 86_400.0),
    unit(Kind::Time, &["wk", "week", "weeks"], 604_800.0),
    unit(Kind::Data, &["b", "byte", "bytes"], 1.0),
    unit(Kind::Data, &["kb", "kilobyte", "kilobytes"], 1e3),
    unit(Kind::Data, &["mb", "megabyte", "megabytes"], 1e6),
    unit(Kind::Data, &["gb", "gigabyte", "gigabytes"], 1e9),
    unit(Kind::Data, &["tb", "terabyte", "terabytes"], 1e12),
    unit(Kind::Data, &["kib", "kibibyte", "kibibytes"], 1024.0),
    unit(Kind::Data, &["mib", "mebibyte", "mebibytes"], 1_048_576.0),
    unit(
        Kind::Data,
        &["gib", "gibibyte", "gibibytes"],
        1_073_741_824.0,
    ),
    unit(
        Kind::Data,
        &["tib", "tebibyte", "tebibytes"],
        1_099_511_627_776.0,
    ),
    unit(
        Kind::Volume,
        &[
            "ml",
            "milliliter",
            "milliliters",
            "millilitre",
            "millilitres",
        ],
        0.001,
    ),
    unit(
        Kind::Volume,
        &["l", "liter", "liters", "litre", "litres"],
        1.0,
    ),
    unit(
        Kind::Volume,
        &["tsp", "teaspoon", "teaspoons"],
        0.004_928_921_593_75,
    ),
    unit(
        Kind::Volume,
        &["tbsp", "tablespoon", "tablespoons"],
        0.014_786_764_781_25,
    ),
    unit(Kind::Volume, &["cup", "cups"], 0.236_588_236_5),
    unit(Kind::Volume, &["gal", "gallon", "gallons"], 3.785_411_784),
    unit(Kind::Area, &["m2", "sqm"], 1.0),
    unit(Kind::Area, &["km2", "sqkm"], 1e6),
    unit(Kind::Area, &["ha", "hectare", "hectares"], 10_000.0),
    unit(Kind::Area, &["ft2", "sqft"], 0.092_903_04),
    unit(Kind::Area, &["acre", "acres"], 4_046.856_422_4),
    unit(Kind::Speed, &["m/s", "mps"], 1.0),
    unit(Kind::Speed, &["km/h", "kmh", "kph"], 1.0 / 3.6),
    unit(Kind::Speed, &["mph", "mi/h"], 0.447_04),
    unit(Kind::Speed, &["kn", "knot", "knots"], 1852.0 / 3600.0),
    Unit {
        kind: Kind::Temperature,
        names: &["k", "kelvin"],
        factor: 1.0,
        offset: 0.0,
    },
    Unit {
        kind: Kind::Temperature,
        names: &["c", "celsius"],
        factor: 1.0,
        offset: 273.15,
    },
    Unit {
        kind: Kind::Temperature,
        names: &["f", "fahrenheit"],
        factor: 5.0 / 9.0,
        offset: 255.372_222_222_222_2,
    },
];

fn find(name: &str) -> Option<&'static Unit> {
    let name = name.to_lowercase();
    UNITS
        .iter()
        .find(|unit| unit.names.contains(&name.as_str()))
}

/// The answer to a question like "5 km in mi".
#[derive(Debug, Clone, PartialEq)]
pub struct Conversion {
    /// What was asked, tidied: "5 km".
    pub question: String,
    /// What it comes to, with its unit: "3.106856 mi".
    pub answer: String,
    /// The number alone, to copy.
    pub number: String,
}

/// `<number> <unit> in|to|as|= <unit>`; `None` if the text is not that, or the units do not
/// measure the same thing.
pub fn convert(input: &str) -> Option<Conversion> {
    let words: Vec<&str> = input.split_whitespace().collect();
    // "5 km in mi", or "5km in mi" with the number stuck to its unit.
    let (amount, from, to) = match words.as_slice() {
        [amount, from, joiner, to] if is_joiner(joiner) => (*amount, *from, *to),
        [stuck, joiner, to] if is_joiner(joiner) => {
            let split = stuck.find(|c: char| c.is_alphabetic() || c == '\u{00B0}')?;
            (&stuck[..split], &stuck[split..], *to)
        }
        _ => return None,
    };
    let (from_name, to_name) = (clean(from), clean(to));
    let (from, to) = (find(&from_name)?, find(&to_name)?);
    if from.kind != to.kind {
        return None;
    }
    let amount: f64 = amount
        .replace(',', ".")
        .parse()
        .ok()
        .filter(|a: &f64| a.is_finite())?;
    let value = (amount * from.factor + from.offset - to.offset) / to.factor;
    if !value.is_finite() {
        return None;
    }
    let number = calc::format(value);
    Some(Conversion {
        question: format!("{} {}", calc::format(amount), from_name),
        answer: format!("{number} {to_name}"),
        number,
    })
}

fn is_joiner(word: &str) -> bool {
    matches!(
        word.to_lowercase().as_str(),
        "in" | "to" | "as" | "=" | "->"
    )
}

/// "°C" is written "c".
fn clean(name: &str) -> String {
    name.trim_start_matches('\u{00B0}').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(input: &str) -> Option<String> {
        convert(input).map(|c| c.answer)
    }

    #[test]
    fn lengths() {
        assert_eq!(ask("5 km in mi").as_deref(), Some("3.106855961 mi"));
        assert_eq!(ask("1 mi to km").as_deref(), Some("1.609344 km"));
        assert_eq!(ask("12 in as cm").as_deref(), Some("30.48 cm"));
        assert_eq!(ask("100 m = ft").as_deref(), Some("328.0839895 ft"));
    }

    #[test]
    fn masses_times_and_volumes() {
        assert_eq!(ask("1 kg to lb").as_deref(), Some("2.204622622 lb"));
        assert_eq!(ask("90 min in h").as_deref(), Some("1.5 h"));
        assert_eq!(ask("2 wk in d").as_deref(), Some("14 d"));
        assert_eq!(ask("1 gal in l").as_deref(), Some("3.785411784 l"));
        assert_eq!(ask("1 ha in m2").as_deref(), Some("10000 m2"));
    }

    #[test]
    fn data_is_decimal_unless_it_says_binary() {
        assert_eq!(ask("2 gb in mb").as_deref(), Some("2000 mb"));
        assert_eq!(ask("2 gib in mib").as_deref(), Some("2048 mib"));
        assert_eq!(ask("1 tb to gib").as_deref(), Some("931.3225746 gib"));
    }

    #[test]
    fn speeds() {
        assert_eq!(ask("36 km/h in m/s").as_deref(), Some("10 m/s"));
        assert_eq!(ask("60 mph to km/h").as_deref(), Some("96.56064 km/h"));
    }

    #[test]
    fn temperatures_have_an_offset() {
        assert_eq!(ask("0 c in f").as_deref(), Some("32 f"));
        assert_eq!(ask("100 c to f").as_deref(), Some("212 f"));
        assert_eq!(ask("32 f to c").as_deref(), Some("0 c"));
        assert_eq!(ask("0 c in k").as_deref(), Some("273.15 k"));
        assert_eq!(ask("-40 c in f").as_deref(), Some("-40 f"));
    }

    #[test]
    fn the_number_may_be_stuck_to_the_unit() {
        assert_eq!(ask("5km in mi").as_deref(), Some("3.106855961 mi"));
        assert_eq!(ask("30c to f").as_deref(), Some("86 f"));
    }

    #[test]
    fn the_question_and_the_number_to_copy() {
        let c = convert("2.50 KM in M").unwrap();
        assert_eq!(c.question, "2.5 KM");
        assert_eq!(c.answer, "2500 M");
        assert_eq!(c.number, "2500");
    }

    #[test]
    fn a_comma_may_be_the_decimal_mark() {
        assert_eq!(ask("1,5 km in m").as_deref(), Some("1500 m"));
    }

    #[test]
    fn units_of_different_kinds_do_not_convert() {
        assert_eq!(ask("5 km in kg"), None);
        assert_eq!(ask("5 c in m"), None);
    }

    #[test]
    fn anything_else_is_not_a_conversion() {
        for input in [
            "",
            "5 km",
            "km in mi",
            "5 in",
            "five km in mi",
            "5 km in",
            "5 km in mi extra",
            "5 foo in mi",
            "firefox",
            "5 + 3",
            "inf km in m",
        ] {
            assert_eq!(ask(input), None, "{input:?}");
        }
    }
}
