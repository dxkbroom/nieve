module.exports = grammar({
  name: 'nieve',

  extras: $ => [/\s/, $.comment],
  word: $ => $.identifier,

  rules: {
    source_file: $ => seq(repeat($.module_import), repeat($.function_declaration)),

    // Keep incomplete selectors in the import so recovery can continue at the next declaration.
    module_import: $ => seq(
      '#![', 'scope', '::', 'import', '(',
      field('module', $.module_path), ',',
      optional(field('selector', $.import_members)),
      field('close', ')'), ']',
    ),

    import_members: $ => seq(
      'members', ':', '[',
      optional(seq(field('member', $.identifier), repeat(seq(',', field('member', $.identifier))))),
      field('close', ']'),
    ),

    module_path: $ => seq($.identifier, repeat(seq('::', $.identifier))),

    function_declaration: $ => seq(
      optional(field('visibility', 'pub')), 'function',
      optional(field('type_parameters', $.type_parameters)), field('name', $.identifier),
      field('parameters', $.parameter_list),
      '->', field('return_type', $.type_name),
      field('body', $.block),
    ),

    parameter_list: $ => seq('(', commaList($.parameter), ')'),

    type_parameters: $ => seq('[', nonemptyCommaList($.identifier), ']'),
    type_arguments: $ => seq('[', nonemptyCommaList($.type_name), ']'),

    parameter: $ => seq(
      optional(field('external_label', choice('_', $.identifier))),
      field('binding', $.identifier), ':', field('type', $.type_name),
    ),

    type_name: $ => $.identifier,
    block: $ => seq(
      '{', repeat(choice($.let_statement, $.expression_statement)),
      optional(field('tail', $._expression)), '}',
    ),

    let_statement: $ => seq(
      'let', field('binding', $.identifier),
      optional(seq(':', field('type', $.type_name))),
      '=', field('value', $._expression), ';',
    ),

    expression_statement: $ => seq(field('value', $._expression), ';'),

    _expression: $ => choice($.call_expression, $.identifier, $.integer, $.block),

    call_expression: $ => seq(
      field('callee', $.identifier),
      optional(field('type_arguments', $.type_arguments)),
      field('arguments', $.argument_list),
    ),

    argument_list: $ => seq('(', commaList($.argument), ')'),

    argument: $ => seq(
      optional(seq(field('label', $.identifier), ':')),
      field('value', $._expression),
    ),

    identifier: _ => /[a-zA-Z_][a-zA-Z_0-9]*/,
    integer: _ => /[0-9]+/,
    comment: _ => token(seq('//', /[^\r\n]*/)),
  },
});

function commaList(rule) {
  return optional(nonemptyCommaList(rule));
}

function nonemptyCommaList(rule) {
  return seq(rule, repeat(seq(',', rule)));
}
