//! Outside-in Wadler printer: groups measure against the remaining width.

use crate::document::Doc;
use crate::options::FormatOptions;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Flat,
    Break,
}

/// Print `doc` according to `options`.
pub fn print(doc: &Doc, options: &FormatOptions) -> String {
    let mut out = String::new();
    let indent_unit = options.indent_string();
    let newline = options.newline();
    let width = options.line_width as usize;
    print_doc(
        doc,
        Mode::Break,
        0,
        width,
        &indent_unit,
        newline,
        &mut out,
        &mut 0,
    );
    if !out.is_empty() && !out.ends_with(newline) {
        out.push_str(newline);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn print_doc(
    doc: &Doc,
    mode: Mode,
    indent: usize,
    width: usize,
    indent_unit: &str,
    newline: &str,
    out: &mut String,
    column: &mut usize,
) {
    match doc {
        Doc::Nil => {}
        Doc::Text(text) => {
            out.push_str(text);
            *column += text.chars().count();
        }
        Doc::Concat(parts) => {
            for part in parts {
                print_doc(part, mode, indent, width, indent_unit, newline, out, column);
            }
        }
        Doc::Group(inner) => {
            let fits = mode == Mode::Flat || fits(inner, Mode::Flat, *column, width);
            let next = if fits { Mode::Flat } else { Mode::Break };
            print_doc(
                inner,
                next,
                indent,
                width,
                indent_unit,
                newline,
                out,
                column,
            );
        }
        Doc::Indent(inner) => {
            print_doc(
                inner,
                mode,
                indent + 1,
                width,
                indent_unit,
                newline,
                out,
                column,
            );
        }
        Doc::SoftLine => {
            if mode == Mode::Flat {
                // nothing
            } else {
                break_line(out, column, indent, indent_unit, newline);
            }
        }
        Doc::Line => {
            if mode == Mode::Flat {
                out.push(' ');
                *column += 1;
            } else {
                break_line(out, column, indent, indent_unit, newline);
            }
        }
        Doc::HardLine => {
            break_line(out, column, indent, indent_unit, newline);
        }
        Doc::IfBreak { broken, flat } => {
            let chosen = if mode == Mode::Break { broken } else { flat };
            print_doc(
                chosen,
                mode,
                indent,
                width,
                indent_unit,
                newline,
                out,
                column,
            );
        }
    }
}

fn break_line(
    out: &mut String,
    column: &mut usize,
    indent: usize,
    indent_unit: &str,
    newline: &str,
) {
    out.push_str(newline);
    for _ in 0..indent {
        out.push_str(indent_unit);
    }
    *column = indent * indent_unit.chars().count();
}

/// Whether `doc` fits on the current line in `mode` without exceeding `width`.
fn fits(doc: &Doc, mode: Mode, column: usize, width: usize) -> bool {
    fits_rec(doc, mode, column, width).is_some()
}

fn fits_rec(doc: &Doc, mode: Mode, column: usize, width: usize) -> Option<usize> {
    if column > width {
        return None;
    }
    match doc {
        Doc::Nil => Some(column),
        Doc::Text(text) => {
            let next = column + text.chars().count();
            (next <= width).then_some(next)
        }
        Doc::Concat(parts) => {
            let mut column = column;
            for part in parts {
                column = fits_rec(part, mode, column, width)?;
            }
            Some(column)
        }
        Doc::Group(inner) => fits_rec(inner, Mode::Flat, column, width),
        // Indent only affects broken layout; flat fitting ignores the indent depth.
        Doc::Indent(inner) => fits_rec(inner, mode, column, width),
        Doc::SoftLine => {
            if mode == Mode::Flat {
                Some(column)
            } else {
                // A break ends the "fits on this line" check successfully for measurement of
                // the remaining suffix on a fresh line; for group fitting we treat a forced
                // break as not fitting the flat layout.
                None
            }
        }
        Doc::Line => {
            if mode == Mode::Flat {
                let next = column + 1;
                (next <= width).then_some(next)
            } else {
                None
            }
        }
        Doc::HardLine => None,
        Doc::IfBreak { broken, flat } => {
            let chosen = if mode == Mode::Break { broken } else { flat };
            fits_rec(chosen, mode, column, width)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Doc;

    #[test]
    fn group_stays_flat_when_it_fits() {
        let doc = Doc::group(Doc::concat([Doc::text("a"), Doc::Line, Doc::text("b")]));
        let printed = print(&doc, &FormatOptions::default());
        assert_eq!(printed, "a b\n");
    }

    #[test]
    fn group_breaks_when_over_width() {
        let doc = Doc::group(Doc::concat([
            Doc::text("hello"),
            Doc::Line,
            Doc::text("world"),
        ]));
        let options = FormatOptions {
            line_width: 8,
            ..FormatOptions::default()
        };
        let printed = print(&doc, &options);
        assert_eq!(printed, "hello\nworld\n");
    }

    #[test]
    fn trailing_comma_only_when_broken() {
        let doc = Doc::group(Doc::concat([
            Doc::text("("),
            Doc::indent(Doc::concat([
                Doc::SoftLine,
                Doc::text("x"),
                Doc::trailing_comma(),
            ])),
            Doc::SoftLine,
            Doc::text(")"),
        ]));
        let wide = print(&doc, &FormatOptions::default());
        assert_eq!(wide, "(x)\n");
        let narrow = FormatOptions {
            line_width: 1,
            ..FormatOptions::default()
        };
        let broken = print(&doc, &narrow);
        assert_eq!(broken, "(\n    x,\n)\n");
    }
}
