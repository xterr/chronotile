//! Numbers in the API schema are JSON `number`s. They are integral in
//! practice, but a float or a null must not fail a whole page.

use serde::{Deserialize, Deserializer};
use serde_json::Number;

fn to_i64(number: &Number) -> i64 {
    number
        .as_i64()
        .or_else(|| {
            number
                .as_u64()
                .map(|v| i64::try_from(v).unwrap_or(i64::MAX))
        })
        // Saturating float-to-int conversion; timestamps and token counts fit.
        .or_else(|| number.as_f64().map(|v| v.round() as i64))
        .unwrap_or(0)
}

pub fn int<'de, D: Deserializer<'de>>(de: D) -> Result<i64, D::Error> {
    Ok(Option::<Number>::deserialize(de)?.map_or(0, |n| to_i64(&n)))
}

pub fn opt_int<'de, D: Deserializer<'de>>(de: D) -> Result<Option<i64>, D::Error> {
    Ok(Option::<Number>::deserialize(de)?.map(|n| to_i64(&n)))
}
