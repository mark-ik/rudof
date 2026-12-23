mod basic_validator;
#[cfg(feature = "sparql-constraints")]
pub(crate) mod prebind;

/// Puts `values_clause` first in the outermost `WHERE` block of `query`.
pub(crate) fn inject_values_into_where(query: &str, values_clause: &str) -> String {
    // ASCII only, so the byte offsets match those of the query
    let upper = query.to_ascii_uppercase();
    if let Some(where_pos) = upper.find("WHERE")
        && let Some(brace_offset) = query[where_pos..].find('{')
    {
        let insert_at = where_pos + brace_offset + 1;
        let mut result = query[..insert_at].to_string();
        result.push(' ');
        result.push_str(values_clause);
        result.push_str(&query[insert_at..]);
        return result;
    }

    format!("{values_clause} {query}")
}
