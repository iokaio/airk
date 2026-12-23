// SPDX-License-Identifier: Apache-2.0
use super::{
    Key, MAX_EXPRESSION_BYTES, SearchExpressionError as Error, SearchExpressionErrorCode as Code,
    SearchExpressionField as Field, SearchExpressionFields, parse,
    parser::{
        bare_target_word, bare_word, check_target, extension_value, language_value, too_long,
    },
    write_key, write_kind, write_match, write_type,
};
use crate::{
    index_catalog::unique_bounded,
    result_page::{MAX_FILTER_VALUES, MatchMode},
};

pub(super) fn format(fields: &SearchExpressionFields) -> Result<String, Error> {
    check_target(&fields.query)?;
    let filters = &fields.filters;
    check_list(&filters.languages, Field::Language)?;
    check_list(&filters.categories, Field::Type)?;
    check_list(&filters.exclude_categories, Field::ExcludeType)?;
    check_list(&filters.extensions, Field::Ext)?;
    check_list(&filters.exclude_extensions, Field::ExcludeExt)?;

    let bare = fields.match_mode != MatchMode::Phrase
        && fields
            .query
            .split(' ')
            .all(|word| bare_word(word) && bare_target_word(word));
    let implied_match = if bare {
        MatchMode::Terms
    } else {
        MatchMode::Phrase
    };
    let mut expr = String::new();
    if bare {
        expr.push_str(&fields.query);
    } else {
        quote(&mut expr, &fields.query);
    }
    if expr.len() > MAX_EXPRESSION_BYTES {
        return Err(too_long(Some(Field::Query)));
    }
    if fields.match_mode != implied_match {
        qualifier(&mut expr, Key::Match, write_match(fields.match_mode), false)?;
    }
    if let Some(kind) = fields.kind {
        qualifier(&mut expr, Key::Kind, write_kind(kind), false)?;
    }
    for language in &filters.languages {
        language_value(language)?;
        qualifier(&mut expr, Key::Language, language, false)?;
    }
    for category in &filters.categories {
        qualifier(&mut expr, Key::Type, write_type(*category), false)?;
    }
    for category in &filters.exclude_categories {
        qualifier(&mut expr, Key::Type, write_type(*category), true)?;
    }
    for suffix in &filters.extensions {
        extension_value(suffix, Field::Ext)?;
        qualifier(&mut expr, Key::Ext, suffix, false)?;
    }
    for suffix in &filters.exclude_extensions {
        extension_value(suffix, Field::ExcludeExt)?;
        qualifier(&mut expr, Key::Ext, suffix, true)?;
    }

    // The output is a proposal until the real parser proves every field.
    match parse(&expr) {
        Ok(decoded) if decoded == *fields => Ok(expr),
        _ => Err(Error::new(
            Code::Unrepresentable,
            "These fields cannot be represented by one search expression.",
            None,
        )),
    }
}

fn check_list<T: Ord>(list: &[T], field: Field) -> Result<(), Error> {
    unique_bounded(list, MAX_FILTER_VALUES).map_err(|_| {
        if list.len() > MAX_FILTER_VALUES {
            Error::new(
                Code::TooManyValues,
                &format!("Use at most {MAX_FILTER_VALUES} values in each filter list."),
                Some(field),
            )
        } else {
            Error::new(
                Code::DuplicateValue,
                "Remove the repeated value from this list.",
                Some(field),
            )
        }
    })
}

fn qualifier(expr: &mut String, key: Key, value: &str, exclude: bool) -> Result<(), Error> {
    let field = key.field(exclude);
    if value.chars().any(char::is_control) {
        return Err(Error::new(
            Code::Unrepresentable,
            "Remove control characters from this field to use it in an expression.",
            Some(field),
        ));
    }
    expr.push_str(if exclude { " NOT " } else { " " });
    expr.push_str(write_key(key));
    expr.push(':');
    if bare_word(value) {
        expr.push_str(value);
    } else {
        quote(expr, value);
    }
    if expr.len() > MAX_EXPRESSION_BYTES {
        return Err(too_long(Some(field)));
    }
    Ok(())
}

fn quote(expr: &mut String, value: &str) {
    expr.push('"');
    for ch in value.chars() {
        if matches!(ch, '"' | '\\') {
            expr.push('\\');
        }
        expr.push(ch);
    }
    expr.push('"');
}
