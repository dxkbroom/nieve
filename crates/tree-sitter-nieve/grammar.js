module.exports = grammar({
  name: 'nieve',

  extras: $ => [/\s/, $.comment],
  word: $ => $.identifier,

  rules: {
    source_file: $ => seq(repeat($.module_import), repeat(choice(
      $.function_declaration, $.struct_declaration, $.const_declaration, $.collection_impl,
    ))),

    // Keep incomplete selectors in the import so recovery can continue at the next declaration.
    module_import: $ => seq(
      '#![', 'scope', '::', 'import', '(',
      field('module', $.module_path), ',',
      optional(field('selector', $.import_members)),
      field('close', ')'), ']',
    ),

    import_members: $ => seq(
      field('category', choice('members', 'types')), ':', '[',
      optional(seq(field('member', $.identifier), repeat(seq(',', field('member', $.identifier))))),
      field('close', ']'),
    ),

    module_path: $ => seq($.identifier, repeat(seq('::', $.identifier))),

    function_declaration: $ => seq(
      optional(field('visibility', 'pub')), 'function',
      optional(field('type_parameters', $.type_parameters)), field('name', $.identifier),
      field('parameters', $.parameter_list),
      '->', field('return_type', $.type_name),
      optional(seq('throws', field('error_type', $.type_name))),
      field('body', $.block),
    ),

    collection_impl: $ => seq('impl', field('trait', $.identifier), 'for',
      field('target', $.identifier), '{',
      repeat($.associated_type), field('constructor', $.function_declaration), '}'),

    associated_type: $ => seq('type', field('name', $.identifier), '=', field('value', $.type_name), ';'),

    struct_declaration: $ => seq(
      optional(field('visibility', 'pub')), 'struct', field('name', $.identifier), '{',
      repeat(seq($.struct_field, ',')), optional($.struct_field),
      repeat($.initializer_declaration), '}',
    ),

    struct_field: $ => seq(
      optional(field('mutability', choice('let', 'var'))),
      field('name', $.identifier), ':', field('type', $.type_name),
      optional(seq('=', field('default', $._expression))),
    ),

    initializer_declaration: $ => seq(
      optional(field('visibility', 'pub')), field('name', 'init'),
      field('parameters', $.parameter_list),
      optional(seq('throws', field('error_type', $.type_name))),
      field('body', $.block),
    ),

    parameter_list: $ => seq('(', commaList($.parameter), ')'),

    type_parameters: $ => seq('<', nonemptyCommaList($.identifier), '>'),
    type_arguments: $ => seq('<', nonemptyCommaList($.type_name), '>'),

    parameter: $ => seq(
      optional(field('external_label', choice('_', $.identifier))),
      field('binding', $.identifier), ':', field('type', $.type_name),
      optional(seq('=', field('default', $._expression))),
    ),

    type_name: $ => seq(field('name', $.identifier), optional(field('arguments', $.type_arguments))),
    block: $ => seq(
      '{', repeat(choice($.let_statement, $.const_declaration, $.assignment, $.expression_statement)),
      optional(field('tail', $._expression)), '}',
    ),

    let_statement: $ => seq(
      field('mutability', choice('let', 'var')), field('binding', $.identifier),
      optional(seq(':', field('type', $.type_name))),
      '=', field('value', $._expression), ';',
    ),

    const_declaration: $ => seq(
      'const', field('binding', $.identifier), optional(seq(':', field('type', $.type_name))),
      '=', field('value', $._expression), ';',
    ),

    assignment: $ => seq(field('target', choice($.identifier, $.field_expression)), '=', field('value', $._expression), ';'),

    expression_statement: $ => seq(field('value', $._expression), ';'),

    _expression: $ => choice(
      $.call_expression, $.field_expression, $.field_construction, $.if_expression,
      $.identifier, $.integer, $.float, $.string, $.numeric_literal, $.boolean, $.block,
      $.collection, $.typed_collection,
    ),

    field_expression: $ => prec.left(seq(field('base', $._expression), '.', field('name', $.identifier))),

    field_construction: $ => seq('Self', '{', commaList($.argument), '}'),

    if_expression: $ => prec.right(seq(
      'if', field('condition', $._expression), field('then', $.block),
      optional(seq('else', field('else', $.block))),
    )),

    call_expression: $ => seq(
      field('callee', choice($.identifier, 'Self')),
      optional(field('type_arguments', $.type_arguments)),
      field('arguments', $.argument_list),
    ),

    argument_list: $ => seq('(', commaList($.argument), ')'),

    argument: $ => seq(
      optional(seq(field('label', $.identifier), ':')),
      field('value', $._expression),
    ),

    identifier: _ => /[a-zA-Z_][a-zA-Z_0-9]*/,
    integer: _ => /-?(0[xX][0-9a-fA-F](_?[0-9a-fA-F])*|0[bB][01](_?[01])*|0[oO][0-7](_?[0-7])*|[0-9](_?[0-9])*)/,
    float: _ => /-?[0-9](_?[0-9])*(\.[0-9](_?[0-9])*([eE][+-]?[0-9](_?[0-9])*)?|[eE][+-]?[0-9](_?[0-9])*)/,
    string: _ => token(seq('"', repeat(choice(/[^"\\\r\n]+/, /\\[^\r\n]/)), '"')),
    numeric_literal: $ => seq('#:', field('type', $.identifier), '(',
      field('value', choice($.integer, $.float)), ')'),

    collection: $ => seq('[', optional(choice(
      field('empty_entries', ':'),
      seq(nonemptyCommaList($.entry), optional(',')),
      seq(nonemptyCommaList($._expression), optional(',')),
    )), ']'),
    entry: $ => seq(field('key', $._expression), ':', field('value', $._expression)),
    typed_collection: $ => seq(field('type', $.type_name), field('value', $.collection)),
    boolean: _ => choice('true', 'false'),
    comment: _ => token(seq('//', /[^\r\n]*/)),
  },
});

function commaList(rule) {
  return optional(nonemptyCommaList(rule));
}

function nonemptyCommaList(rule) {
  return seq(rule, repeat(seq(',', rule)));
}
