// =============================================================================
// Rename: the places a name is renamed at, and whether a new name will do
// =============================================================================

use encantis_compiler::ast::{Declaration, ExportItem, Module, Pattern};
use encantis_compiler::checker::{TypeCheckResult, BUILTIN_NAMES};
use encantis_compiler::queries::rename;
use encantis_compiler::types::PRIMITIVE_NAMES;

use crate::scan::name_after;
use crate::text::{is_space, units, Text};
use crate::words::is_keyword;

#[derive(Clone, Debug)]
pub struct RenamePlan {
    pub name: String,
    // Where the name is written, each place renamed, in order
    pub places: Vec<usize>,
    // Of those, the places where the name is a field's: a shorthand there,
    // `x:`, keeps the variable it stands for (`px: x`)
    pub fields: Vec<usize>,
    // Where an export takes its name from its function or global (`export
    // func add`): there the name it is exported by is written, so that the
    // module's exports stay as they are (`export "add" func plus`).
    pub exports: Vec<usize>,
    // Where the name is a field's (a struct's, a named result's), where the
    // module declares it: other modules may name it too
    pub field: Option<usize>,
}

pub enum Planned {
    Plan(RenamePlan),
    Refused(String),
}

// What renaming the name at an offset renames, or why it cannot be renamed,
// or null where no name of the module's is written there (a builtin, a
// keyword)
pub fn plan_rename(text: &Text, module: &Module, check: &TypeCheckResult, offset: usize) -> Option<Planned> {
    let found = rename(&text.str, module, check, offset as u64)?;
    // A declaration that is defined where it starts (a data of a test) starts
    // with a keyword, which is no name of its.
    if is_keyword(&found.old_name) {
        return None;
    }
    if let Some(refused) = found.refused {
        return Some(Planned::Refused(refused));
    }
    if found.locations.is_empty() {
        return None;
    }
    let mut places: Vec<usize> = found.locations.iter().map(|l| l.offset as usize).collect();
    places.sort();
    let fields: Vec<usize> = found.locations.iter().filter(|l| l.field).map(|l| l.offset as usize).collect();
    let mut exports: Vec<usize> = Vec::new();
    for decl in &module.decls {
        let Declaration::Export(decl) = decl else { continue };
        let item = &decl.item;
        // The name is the export's own where no string is written before the item.
        if text.units(decl.span.start as usize, item.span().start as usize).contains(&(b'"' as u16)) {
            continue;
        }
        let own: Option<&str> = match item {
            ExportItem::Func(f) => f.ident.as_deref(),
            ExportItem::TypeFunc(t) => Some(&t.ident),
            ExportItem::Global(g) => match &g.pattern {
                Pattern::Ident(p) => Some(&p.name),
                _ => None,
            },
            _ => None,
        };
        if let Some(own) = own {
            if own == found.old_name && name_after(text, own, item.span().start as usize).is_some_and(|at| places.contains(&at)) {
                exports.push(item.span().start as usize);
            }
        }
    }
    Some(Planned::Plan(RenamePlan { name: found.old_name, places, fields, exports, field: found.field.map(|f| f as usize) }))
}

// Why a name cannot take the place of another, or null where it can: a value
// is named with a lower case letter first and a type with an upper case one,
// and neither is a word of the language or a builtin.
pub fn refused_name(old: &str, name: &str) -> Option<String> {
    let ty = old.chars().next().is_some_and(|c| c.is_ascii_uppercase());
    let first = name.chars().next();
    let starts = first.is_some_and(|c| if ty { c.is_ascii_uppercase() } else { c.is_ascii_lowercase() });
    let rest = name.chars().skip(1).all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !starts || !rest || name.ends_with('-') {
        return Some(if ty {
            format!("'{name}' is not a type's name: it starts with an upper case letter, followed by letters, digits, _ and -")
        } else {
            format!("'{name}' is not a name: it starts with a lower case letter, followed by letters, digits, _ and -")
        });
    }
    if is_keyword(name) {
        return Some(format!("'{name}' is a keyword"));
    }
    if PRIMITIVE_NAMES.contains(&name) {
        return Some(format!("'{name}' is a type"));
    }
    if BUILTIN_NAMES.contains(&name) {
        return Some(format!("'{name}' is a builtin"));
    }
    None
}

#[derive(Clone, Debug)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub new_text: String,
    pub from: Option<usize>,
}

pub struct Renamed {
    pub text: Text,
    pub edits: Vec<Edit>,
    pub places: Vec<usize>,
}

// The text renamed, its edits (in order, by offsets of the text), and where
// the name is written in the renamed text. A shorthand, `count:` for a field
// and the variable of its name (`let (count:, clipped:) = f()`,
// `Point(x:, y:)`), is written out where one of them is renamed and the other
// keeps its name: the field, `let (count: total, clipped:)`, or the variable,
// `let (total: count, clipped:)`. Such an edit's `from` is where the
// shorthand starts: all it writes stands for the shorthand, the field and its
// value, which an error of either is said at.
pub fn apply_rename(text: &Text, plan: &RenamePlan, name: &str) -> Renamed {
    let old_len = units(&plan.name).len();
    // (the edit, the place of the name in what it writes)
    let mut edits: Vec<(Edit, i64)> = plan
        .places
        .iter()
        .map(|&start| {
            let after = start + old_len;
            // /^:\s*(?=[,)])/
            let shorthand = text.at(after) == b':' as u16 && {
                let mut i = after + 1;
                while i < text.len() && is_space(text.at(i)) {
                    i += 1;
                }
                text.at(i) == b',' as u16 || text.at(i) == b')' as u16
            };
            if !shorthand {
                return (Edit { start, end: after, new_text: name.to_string(), from: None }, 0);
            }
            if plan.fields.contains(&start) {
                (Edit { start, end: after + 1, new_text: format!("{name}: {}", plan.name), from: Some(start) }, 0)
            } else {
                (Edit { start: after + 1, end: after + 1, new_text: format!(" {name}"), from: Some(start) }, 1)
            }
        })
        .chain(plan.exports.iter().map(|&start| (Edit { start, end: start, new_text: format!("\"{}\" ", plan.name), from: None }, -1)))
        .collect();
    edits.sort_by(|a, b| a.0.start.cmp(&b.0.start).then(a.0.end.cmp(&b.0.end)));
    let mut out: Vec<u16> = Vec::new();
    let mut at = 0;
    let mut places: Vec<usize> = Vec::new();
    for (edit, place) in &edits {
        out.extend_from_slice(text.units(at, edit.start));
        if *place >= 0 {
            places.push(out.len() + *place as usize);
        }
        out.extend(edit.new_text.encode_utf16());
        at = edit.end;
    }
    out.extend_from_slice(text.units(at, text.len()));
    Renamed { text: Text::from_units(out), edits: edits.into_iter().map(|(edit, _)| edit).collect(), places }
}
