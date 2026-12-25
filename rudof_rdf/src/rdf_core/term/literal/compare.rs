//! The order of literals by their values, which SHACL takes from the `<` operator of SPARQL, and the lexical forms of
//! dates, times and durations.

use super::literal::{check_literal_datatype, is_long_number};
use super::{ConcreteLiteral, NumericLiteral};
use crate::rdf_core::vocabs::XsdVocab;
use oxsdatatypes::{
    Date, DateTime, DayTimeDuration, Duration, GDay, GMonth, GMonthDay, GYear, GYearMonth, Time, YearMonthDuration,
};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::str::FromStr;

impl ConcreteLiteral {
    /// Compares the values of two literals as the `<` operator of SPARQL does. Returns `None` if the
    /// operator is an error for them.
    ///
    /// SPARQL compares numbers of all the numeric datatypes, strings, booleans and `xsd:dateTime` values.
    /// This method also compares strings of the same language, and the other dates, times and durations.
    /// SPARQL lets an implementation add such rows to its table of operators.
    ///
    /// See: <https://www.w3.org/TR/sparql12-query/#OperatorMapping>
    pub fn compare_values(&self, other: &Self) -> Option<Ordering> {
        match (&*self.typed()?, &*other.typed()?) {
            (Self::NumericLiteral(a), Self::NumericLiteral(b)) => a.compare_values(b),
            (Self::BooleanLiteral(a), Self::BooleanLiteral(b)) => Some(a.cmp(b)),
            (Self::DatetimeLiteral(a), Self::DatetimeLiteral(b)) => a.partial_cmp(b),
            (
                Self::StringLiteral {
                    lexical_form: a,
                    lang: a_lang,
                    direction: a_direction,
                },
                Self::StringLiteral {
                    lexical_form: b,
                    lang: b_lang,
                    direction: b_direction,
                },
            ) => (a_lang == b_lang && a_direction == b_direction).then(|| a.cmp(b)),
            (
                Self::DatatypeLiteral {
                    lexical_form: a,
                    datatype: a_datatype,
                },
                Self::DatatypeLiteral {
                    lexical_form: b,
                    datatype: b_datatype,
                },
            ) => compare_times(
                (a, a_datatype.get_iri().ok()?.as_str()),
                (b, b_datatype.get_iri().ok()?.as_str()),
            ),
            _ => None,
        }
    }

    /// Whether this is a date, a time or a duration whose lexical form XSD does not have, such as
    /// `"2016-07"^^xsd:date`. [`Self::into_checked_literal`] only looks at the datatypes that are operands in SPARQL.
    /// Of these times, `xsd:dateTime` is the only one.
    pub fn is_ill_formed_time(&self) -> bool {
        let Self::DatatypeLiteral { lexical_form, datatype } = self else {
            return false;
        };
        let datatype = datatype.get_iri().map_or("", |iri| iri.as_str());
        match datatype {
            XsdVocab::XSD_DATE_TIME_STAMP => {
                let date_time = lexical_form.parse::<DateTime>().ok();
                date_time.and_then(DateTime::timezone_offset).is_none()
            },
            XsdVocab::XSD_DATE => lexical_form.parse::<Date>().is_err(),
            XsdVocab::XSD_TIME => lexical_form.parse::<Time>().is_err(),
            XsdVocab::XSD_G_YEAR => lexical_form.parse::<GYear>().is_err(),
            XsdVocab::XSD_G_YEAR_MONTH => lexical_form.parse::<GYearMonth>().is_err(),
            XsdVocab::XSD_G_MONTH => lexical_form.parse::<GMonth>().is_err(),
            XsdVocab::XSD_G_MONTH_DAY => lexical_form.parse::<GMonthDay>().is_err(),
            XsdVocab::XSD_G_DAY => lexical_form.parse::<GDay>().is_err(),
            XsdVocab::XSD_DURATION | XsdVocab::XSD_YEAR_MONTH_DURATION | XsdVocab::XSD_DAY_TIME_DURATION => {
                duration(lexical_form, datatype).is_none()
            },
            _ => false,
        }
    }

    /// The literal as the variant of its value, if there is one.
    pub(super) fn typed(&self) -> Option<Cow<'_, Self>> {
        let Self::DatatypeLiteral { lexical_form, datatype } = self else {
            return Some(Cow::Borrowed(self));
        };
        let datatype_iri = datatype.get_iri().ok()?.as_str();
        let typed = match datatype_iri {
            XsdVocab::XSD_INT => Self::integer(Self::parse_int(lexical_form).ok()?.into()),
            XsdVocab::XSD_DATE_TIME_STAMP => Self::datetime(Self::parse_datetime(lexical_form).ok()?),
            XsdVocab::XSD_STRING => Self::str(lexical_form),
            _ => match check_literal_datatype(lexical_form, datatype).ok()? {
                // Not exact, but near enough to compare it with a number that a variant holds
                Self::DatatypeLiteral { .. } if is_long_number(lexical_form, datatype_iri) => {
                    Self::double(lexical_form.parse().ok()?)
                },
                typed => typed,
            },
        };
        Some(Cow::Owned(typed))
    }
}

fn duration(lexical_form: &str, datatype: &str) -> Option<Duration> {
    match datatype {
        XsdVocab::XSD_DURATION => lexical_form.parse().ok(),
        XsdVocab::XSD_YEAR_MONTH_DURATION => Some(lexical_form.parse::<YearMonthDuration>().ok()?.into()),
        XsdVocab::XSD_DAY_TIME_DURATION => Some(lexical_form.parse::<DayTimeDuration>().ok()?.into()),
        _ => None,
    }
}

/// Compares two dates, times or durations, each given as its lexical form and its datatype.
fn compare_times((a, a_datatype): (&str, &str), (b, b_datatype): (&str, &str)) -> Option<Ordering> {
    fn compare<T: FromStr + PartialOrd>(a: &str, b: &str) -> Option<Ordering> {
        a.parse::<T>().ok()?.partial_cmp(&b.parse().ok()?)
    }
    match a_datatype {
        _ if a_datatype != b_datatype => duration(a, a_datatype)?.partial_cmp(&duration(b, b_datatype)?),
        XsdVocab::XSD_DATE => compare::<Date>(a, b),
        XsdVocab::XSD_TIME => compare::<Time>(a, b),
        XsdVocab::XSD_G_YEAR => compare::<GYear>(a, b),
        XsdVocab::XSD_G_YEAR_MONTH => compare::<GYearMonth>(a, b),
        XsdVocab::XSD_G_MONTH => compare::<GMonth>(a, b),
        XsdVocab::XSD_G_MONTH_DAY => compare::<GMonthDay>(a, b),
        XsdVocab::XSD_G_DAY => compare::<GDay>(a, b),
        _ => duration(a, a_datatype)?.partial_cmp(&duration(b, b_datatype)?),
    }
}

impl NumericLiteral {
    /// Compares two numbers as the `<` operator of SPARQL does: as doubles if one of them is an `xsd:double`,
    /// else as floats if one of them is an `xsd:float`, and else exactly. Nothing is comparable with `NaN`.
    pub fn compare_values(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Double(_), _) | (_, Self::Double(_)) => self.to_double()?.partial_cmp(&other.to_double()?),
            (Self::Float(_), _) | (_, Self::Float(_)) => self.to_float()?.partial_cmp(&other.to_float()?),
            _ => match (self.to_integer(), other.to_integer()) {
                (Some(a), Some(b)) => Some(a.cmp(&b)),
                _ => self.to_decimal()?.partial_cmp(&other.to_decimal()?),
            },
        }
    }

    fn to_double(&self) -> Option<f64> {
        match self {
            Self::Double(n) => Some(*n),
            Self::Float(n) => Some((*n).into()),
            // The text of a decimal gives the double nearest to it
            _ => self
                .to_integer()
                .map(|n| n as f64)
                .or_else(|| self.to_string().parse().ok()),
        }
    }

    fn to_float(&self) -> Option<f32> {
        match self {
            Self::Float(n) => Some(*n),
            _ => self
                .to_integer()
                .map(|n| n as f32)
                .or_else(|| self.to_string().parse().ok()),
        }
    }

    /// The value of a number of an integer datatype.
    fn to_integer(&self) -> Option<i128> {
        match self {
            Self::Integer(n) | Self::NegativeInteger(n) | Self::NonPositiveInteger(n) => Some(*n),
            Self::NonNegativeInteger(n) | Self::PositiveInteger(n) => i128::try_from(*n).ok(),
            Self::Long(n) => Some((*n).into()),
            Self::Short(n) => Some((*n).into()),
            Self::Byte(n) => Some((*n).into()),
            Self::UnsignedLong(n) => Some((*n).into()),
            Self::UnsignedInt(n) => Some((*n).into()),
            Self::UnsignedShort(n) => Some((*n).into()),
            Self::UnsignedByte(n) => Some((*n).into()),
            Self::Decimal(_) | Self::Double(_) | Self::Float(_) => None,
        }
    }
}
