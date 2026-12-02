module.exports = grammar({
  name: 'nieve',

  extras: $ => [/\s/, $.comment],
  word: $ => $.identifier,

  rules: {
    source_file: $ => repeat($.function_declaration),

    function_declaration: $ => seq(
      'function', field('name', $.identifier),
      field('parameters', $.parameter_list),
      '->', field('return_type', $.type_name),
      field('body', $.block),
    ),

    parameter_list: $ => seq('(', commaList($.parameter), ')'),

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
      field('callee', $.identifier), field('arguments', $.argument_list),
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
  return optional(seq(rule, repeat(seq(',', rule))));
}
