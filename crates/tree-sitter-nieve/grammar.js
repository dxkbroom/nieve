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
    block: $ => seq('{', field('tail', $._expression), '}'),

    _expression: $ => choice($.call_expression, $.identifier, $.integer),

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
