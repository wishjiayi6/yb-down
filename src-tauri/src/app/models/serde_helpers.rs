use serde::{Deserialize, Deserializer};

/// 自定义反序列化函数：将 JSON 值（数字或数字字符串）宽容解析为 Option<u64>，浮点数四舍五入。
pub(in crate::app) fn deserialize_optional_u64<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Number(number)) => {
            if let Some(unsigned) = number.as_u64() {
                Some(unsigned)
            } else {
                number
                    .as_f64()
                    .filter(|float| float.is_finite())
                    .map(|float| float.round().max(0.0) as u64)
            }
        }
        Some(serde_json::Value::String(text)) => {
            let trimmed = text.trim();
            trimmed.parse::<u64>().ok().or_else(|| {
                trimmed
                    .parse::<f64>()
                    .ok()
                    .filter(|float| float.is_finite())
                    .map(|float| float.round().max(0.0) as u64)
            })
        }
        _ => None,
    })
}

pub(in crate::app) fn deserialize_optional_i64<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Number(number)) => {
            if let Some(signed) = number.as_i64() {
                Some(signed)
            } else {
                number
                    .as_f64()
                    .filter(|float| float.is_finite())
                    .map(|float| float.round() as i64)
            }
        }
        Some(serde_json::Value::String(text)) => {
            let trimmed = text.trim();
            trimmed.parse::<i64>().ok().or_else(|| {
                trimmed
                    .parse::<f64>()
                    .ok()
                    .filter(|float| float.is_finite())
                    .map(|float| float.round() as i64)
            })
        }
        _ => None,
    })
}

/// 自定义反序列化函数：将 JSON 值（数字或数字字符串）宽容解析为 Option<f64>。
pub(in crate::app) fn deserialize_optional_f64<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Number(number)) => {
            number.as_f64().filter(|float| float.is_finite())
        }
        Some(serde_json::Value::String(text)) => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|float| float.is_finite()),
        _ => None,
    })
}

/// 将 JSON 字段解析为可选字符串，并过滤空白值。
pub(in crate::app) fn deserialize_optional_string<'de, D>(
    deserializer: D,
) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::String(text)) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then_some(trimmed.to_string())
        }
        Some(serde_json::Value::Number(number)) => Some(number.to_string()),
        Some(serde_json::Value::Bool(boolean)) => Some(boolean.to_string()),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Deserialize)]
    struct Sample {
        #[serde(default, deserialize_with = "deserialize_optional_u64")]
        u: Option<u64>,
        #[serde(default, deserialize_with = "deserialize_optional_i64")]
        i: Option<i64>,
        #[serde(default, deserialize_with = "deserialize_optional_f64")]
        f: Option<f64>,
        #[serde(default, deserialize_with = "deserialize_optional_string")]
        s: Option<String>,
    }

    #[test]
    fn serde_helpers_parse_numbers_strings_booleans_and_nulls() {
        let parsed: Sample = serde_json::from_str(
            r#"{"u": " 42.6 ", "i": "-12.7", "f": "3.25", "s": "  hello  "}"#,
        )
        .expect("parse strings");
        assert_eq!(parsed.u, Some(43));
        assert_eq!(parsed.i, Some(-13));
        assert_eq!(parsed.f, Some(3.25));
        assert_eq!(parsed.s.as_deref(), Some("hello"));

        let from_primitives: Sample =
            serde_json::from_str(r#"{"u": -5, "i": 99, "f": 1.5, "s": 12345}"#)
                .expect("parse primitives");
        assert_eq!(from_primitives.u, Some(0));
        assert_eq!(from_primitives.i, Some(99));
        assert_eq!(from_primitives.f, Some(1.5));
        assert_eq!(from_primitives.s.as_deref(), Some("12345"));

        let empty: Sample =
            serde_json::from_str(r#"{"u": null, "i": "bad", "f": null, "s": "   "}"#)
                .expect("parse empty");
        assert_eq!(empty.u, None);
        assert_eq!(empty.i, None);
        assert_eq!(empty.f, None);
        assert_eq!(empty.s, None);

        // Reject NaN/Inf and preserve 64-bit integer precision beyond 2^53
        let edge: Sample = serde_json::from_str(
            r#"{"u": "9007199254740993", "i": "NaN", "f": "inf", "s": true}"#,
        )
        .expect("parse edge cases");
        assert_eq!(edge.u, Some(9_007_199_254_740_993));
        assert_eq!(edge.i, None);
        assert_eq!(edge.f, None);
        assert_eq!(edge.s.as_deref(), Some("true"));
    }
}
