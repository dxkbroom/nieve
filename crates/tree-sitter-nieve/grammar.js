module.exports = grammar({
  name: 'nieve',

  extras: $ => [/\s/, $.comment],
  // String, char and byte literals come from src/scanner.c, which tracks open literals.
  externals: $ => [
    $._string_start,
    $._byte_string_start,
    $.string_content,
    $.escape_sequence,
    $._string_end,
    $.raw_string,
    $._raw_byte_string,
    $.char,
    $.byte,
    $._interpolation_start,
    $._error_sentinel,
  ],
  word: $ => $.identifier,
  conflicts: $ => [
    [$._effect_clause],
    [$.lambda_expression], [$.type_name],
    [$.incomplete_effect_projection, $.qualified_name],
    [$.parameter, $._binding_type_parameter],
    [$.type_arguments, $.trait_arguments],
    [$.effect_application, $._primary_expression],
    [$.effect_application, $.type_name],
    [$.effect_application, $.effect_specification],
    [$.requires_clause],
  ],

  rules: {
    source_file: $ => seq(repeat($.inner_annotation), repeat(choice(
      $.function_declaration, $.struct_declaration, $.enum_declaration,
      alias($.module_constant, $.const_declaration),
      $.operation_declaration, $.impl_declaration, $.inherent_impl,
      $.type_declaration, $.trait_declaration, $.attribute_declaration,
      $.diagnostic_declaration, $.requirement_declaration,
    ))),

    // `diagnostic` and `requirement` also start declarations, which an empty `#[` may precede.
    module_path: $ => seq(
      choice(
        $.identifier,
        alias('diagnostic', $.identifier),
        alias('requirement', $.identifier),
      ),
      repeat(seq('::', $.identifier)),
    ),

    // Keep incomplete attributes attached to the next declaration for recovery and completion.
    annotation: $ => prec.right(seq('#[', optional($._annotation_contents), optional(field('close', ']')))),
    _outer_annotation: $ => choice($.annotation, $.doc_comment),
    inner_annotation: $ => prec.right(seq('#![', optional($._annotation_contents), optional(field('close', ']')))),
    _annotation_contents: $ => prec.right(seq(
      field('name', $.module_path),
      optional(field('arguments', $.argument_list)),
    )),

    typed_literal: $ => seq('#:', field('target', choice($._identifier, $.qualified_name)),
      optional(field('type_arguments', $.type_arguments)), field('arguments', $.argument_list)),

    attribute_declaration: $ => seq(
      repeat($._outer_annotation), optional(field('visibility', 'pub')), 'attribute',
      field('name', $._identifier), optional(field('type_parameters', $.type_parameters)),
      field('parameters', $.parameter_list), optional(seq('->', field('return_type', $.type_name))),
      choice(field('body', $.block), ';'),
    ),

    operation_declaration: $ => seq(repeat($._outer_annotation), optional(field('visibility', 'pub')),
      'operation', field('name', $._identifier), ';'),
    diagnostic_declaration: $ => seq(repeat($._outer_annotation), optional(field('visibility', 'pub')),
      'diagnostic', field('name', $._identifier), ';'),
    requirement_declaration: $ => seq(repeat($._outer_annotation), optional(field('visibility', 'pub')),
      'requirement', field('name', $._identifier), ':', field('type', $.type_name), ';'),
    type_declaration: $ => seq(repeat($._outer_annotation), optional(field('visibility', 'pub')),
      'type', field('name', $._identifier), optional(field('type_parameters', $.type_parameters)),
      optional(field('constraints', $.constraints)),
      optional(seq('=', field('target', $.type_name))), ';'),
    _effect_clause: $ => choice(
      seq('throws', field('error_type', $.type_name)),
      seq(field('effects_keyword', 'effects'), optional(field('effects', $.effect_specification))),
    ),
    requires_clause: $ => seq('requires', nonemptyCommaList($.required)),
    // Prefer `name(pending)` over ending the requirement before a following `(`.
    required: $ => prec.right(seq(
      field('name', choice($._identifier, $.qualified_name)),
      optional(seq('(', field('pending', $.effect_specification), ')')),
    )),

    effect_specification: $ => choice(
      $.effect_set,
      $.effect_application,
      field('projection', choice($._identifier, $.qualified_name)),
      field('projection', $.incomplete_effect_projection),
    ),

    effect_application: $ => seq(
      field('operator', choice($._identifier, $.qualified_name)),
      '(',
      field('operand', choice($._identifier, $.qualified_name)),
      optional(seq(',', field('requirement', choice(
        $._identifier,
        $.qualified_name,
        // `requirement` is a declaration keyword, but satisfy's second operand names a binding.
        alias('requirement', $.identifier),
      )))),
      ')',
    ),

    incomplete_effect_projection: $ => seq($._identifier, '::'),

    effect_set: $ => prec.right(1, choice(
      seq(field('suspends', 'suspend'), optional(seq('throws', field('errors', $.type_name)))),
      seq('throws', field('errors', $.type_name)),
    )),

    constraints: $ => seq('when', nonemptyCommaList($.constraint)),
    constraint: $ => seq(
      field('subject', choice($._identifier, $.qualified_name)), ':', field('bound', $.type_name),
    ),

    trait_declaration: $ => seq(
      repeat($._outer_annotation), optional(field('visibility', 'pub')), 'trait',
      field('name', $._identifier), optional(field('type_parameters', $.type_parameters)),
      optional(seq(':', field('parents', $.trait_parents))),
      '{', repeat(choice($.trait_method, $.associated_type_declaration, $.associated_effect_declaration)), '}',
    ),

    trait_parents: $ => nonemptyCommaList($.type_name),

    trait_method: $ => seq(
      repeat($._outer_annotation), 'function', field('name', $._identifier),
      optional(field('type_parameters', alias($.callable_parameters, $.type_parameters))),
      field('parameters', $.parameter_list), '->', field('return_type', $.type_name),
      optional($._effect_clause), optional(field('requires', $.requires_clause)),
      optional(field('constraints', $.constraints)),
      choice(field('body', $.block), ';'),
    ),

    associated_type_declaration: $ => seq(
      'type', field('name', $._identifier), optional(seq(':', field('bound', $.type_name))), ';',
    ),
    associated_effect_declaration: $ => seq('effect', field('name', $._identifier), ';'),
    associated_effect: $ => seq(
      'effect', field('name', $._identifier), '=', optional(field('value', $.effect_specification)), ';',
    ),

    // The subject names a trait or an operation; name resolution decides which.
    impl_declaration: $ => seq(
      repeat($._outer_annotation),
      optional(field('visibility', 'pub')), 'impl',
      optional(field('type_parameters', $.type_parameters)),
      field('subject', $.type_name), 'for', field('target', $.type_name),
      optional(field('constraints', $.constraints)),
      '{', repeat(choice($.function_declaration, $.associated_type, $.associated_effect)), '}',
    ),

    qualified_name: $ => seq($._identifier, repeat1(seq('::', $._identifier))),

    function_declaration: $ => seq(
      repeat($._outer_annotation), optional(field('visibility', 'pub')),
      field('kind', choice('function', 'literal', 'loader', 'searcher')),
      field('name', $._identifier), optional(field('type_parameters', alias($.callable_parameters, $.type_parameters))),
      field('parameters', $.parameter_list),
      '->', field('return_type', $.type_name),
      optional($._effect_clause), optional(field('requires', $.requires_clause)),
      optional(field('constraints', $.constraints)),
      choice(field('body', $.block), ';'),
    ),

    inherent_impl: $ => seq(
      repeat($._outer_annotation), optional(field('visibility', 'pub')), 'impl',
      optional(field('type_parameters', $.type_parameters)), field('target', $.type_name),
      '{', repeat($.function_declaration), '}',
    ),

    associated_type: $ => seq('type', field('name', $._identifier), '=', field('value', $.type_name), ';'),

    struct_declaration: $ => seq(
      repeat($._outer_annotation), optional(field('visibility', 'pub')), 'struct', field('name', $._identifier),
      optional(field('type_parameters', $.type_parameters)), '{',
      repeat(seq($.struct_field, ',')), optional($.struct_field),
      repeat($.initializer_declaration), '}',
    ),

    enum_declaration: $ => seq(
      repeat($._outer_annotation), optional(field('visibility', 'pub')), 'enum', field('name', $._identifier),
      optional(field('type_parameters', $.type_parameters)), '{',
      repeat(seq($.enum_variant, ',')), optional($.enum_variant),
      '}',
    ),

    enum_variant: $ => seq(
      repeat($._outer_annotation),
      field('name', $._identifier),
      optional(choice(
        seq('(', field('payload', $.type_name), ')'),
        seq('{', repeat(seq($.enum_field, ',')), optional($.enum_field), '}'),
      )),
    ),

    enum_field: $ => seq(
      repeat($._outer_annotation),
      field('name', $._identifier), ':', field('type', $.type_name),
    ),

    struct_field: $ => seq(
      repeat($._outer_annotation),
      optional(field('visibility', 'pub')),
      optional(field('mutability', choice('let', 'var'))),
      field('name', $._identifier), ':', field('type', $.type_name),
      optional(seq('=', field('default', $._expression))),
    ),

    initializer_declaration: $ => seq(
      repeat($._outer_annotation),
      optional(field('visibility', 'pub')), field('name', 'init'),
      field('parameters', $.parameter_list),
      optional($._effect_clause), optional(field('requires', $.requires_clause)),
      field('body', $.block),
    ),

    parameter_list: $ => seq('(', commaList($.parameter), ')'),

    type_parameters: $ => seq('<', nonemptyCommaList($._identifier), '>'),
    callable_parameters: $ => seq('<', nonemptyCommaList(choice($._identifier, $.effect_parameter)), '>'),
    effect_parameter: $ => seq('effect', field('name', $._identifier)),
    type_arguments: $ => seq('<', nonemptyCommaList($.type_name), '>'),

    trait_arguments: $ => seq('<',
      repeat(seq($.type_name, ',')), nonemptyCommaList($.trait_argument), '>'),
    trait_argument: $ => seq(
      field('name', $._identifier), ':', field('value', choice($.type_name, $.effect_set)),
    ),

    parameter: $ => seq(repeat($._outer_annotation), choice(
      seq(optional(field('mode', 'var')), field('receiver', 'self')),
      seq(
        optional(field('external_label', choice('_', $._identifier))),
        optional(field('mode', 'var')),
        field('binding', $._identifier), ':', field('type', $.type_name),
        optional(seq('=', field('default', $._expression))),
      ),
    )),

    // Named types keep the historical `type_name` shape (`name` / `arguments`).
    // Function types and unions are the same node with different fields, so
    // highlights and recovery that look for `type_name` still match.
    type_name: $ => choice(
      prec.dynamic(-1, $.effect_application),
      prec.left(1, seq(field('left', $.type_name), '|', field('right', $.type_name))),
      prec.right(2, seq(
        repeat($._outer_annotation), 'function',
        field('parameters', $.parameter_list),
        '->',
        field('return_type', $.type_name),
        optional($._effect_clause),
        optional(field('requires', $.requires_clause)),
      )),
      seq(
        field('name', choice($._identifier, $.qualified_name)),
        optional(field('arguments', choice($.type_arguments, $.trait_arguments))),
      ),
    ),
    _statement: $ => seq(repeat($._outer_annotation), choice(
      $.let_statement, alias($.incomplete_callable_binding, $.let_statement),
      $.const_declaration, $.assignment, $.while_statement, $.for_statement, $.defer_statement, $.expression_statement,
    )),

    block: $ => seq(
      '{',
      repeat($._statement),
      optional(field('tail', $._expression)),
      '}',
    ),

    lambda_expression: $ => seq(
      repeat($._outer_annotation),
      '{',
      field('parameters', $.lambda_parameters),
      '->',
      repeat($._statement),
      optional(field('tail', $._expression)),
      '}',
    ),

    lambda_parameters: $ => seq(
      $.lambda_parameter,
      repeat(seq(',', $.lambda_parameter)),
      optional(','),
    ),

    lambda_parameter: $ => seq(
      repeat($._outer_annotation),
      optional(field('external_label', choice('_', $._identifier))),
      optional(field('mode', 'var')),
      field('binding', $._identifier),
      optional(seq(':', field('type', $.type_name))),
    ),

    let_statement: $ => seq(choice(
      seq(field('mutability', 'var'), $._named_binding),
      seq(field('mutability', 'let'), choice(
        $._named_binding,
        seq(field('pattern', alias($.destructuring_pattern, $.pattern)),
          '=', field('value', $._if_condition)),
      ), optional(seq('else', field('else', $.block)))),
    ), ';'),

    _named_binding: $ => seq(
      field('binding', $._identifier), optional(seq(':', field('type', $.type_name))),
      '=', field('value', $._expression),
    ),

    // Keep a partial callable type from consuming the next function declaration.
    incomplete_callable_binding: $ => prec.right(seq(
      field('mutability', choice('let', 'var')), field('binding', $._identifier), ':',
      field('incomplete_type', 'function'), '(', commaList($._binding_type_parameter),
    )),

    _binding_type_parameter: $ => seq(
      optional(choice('_', $._identifier)), $._identifier, ':', $.type_name,
    ),

    module_constant: $ => seq(repeat($._outer_annotation), optional(field('visibility', 'pub')), $._const_binding),

    const_declaration: $ => $._const_binding,

    _const_binding: $ => seq(
      'const', field('binding', $._identifier), optional(seq(':', field('type', $.type_name))),
      '=', field('value', $._expression), ';',
    ),

    assignment: $ => seq(
      field('target', choice($._identifier, 'self', $.implicit_parameter, $.field_expression)),
      '=',
      field('value', $._expression),
      ';',
    ),

    expression_statement: $ => seq(field('value', $._expression), ';'),

    _expression: $ => choice($._value_expression, $.pipeline_expression, $.composition_expression),

    // Trailing lambdas are a postfix of a completed call or callee. They are not
    // part of an `if` condition, so `if ready { 1 }` keeps today's meaning.
    _value_expression: $ => prec.right(choice(alias($.trailing_call, $.call_expression), $._primary_expression)),

    _if_condition: $ => choice($._primary_expression, $.pipeline_expression, $.composition_expression),

    _primary_expression: $ => choice(
      $.call_expression, $.field_expression, $.variant_shorthand, $.field_construction,
      $.if_expression, $.match_expression, $.jump_expression, $._identifier, 'self', $.qualified_name, $.integer, $.float, $.string, $.raw_string, $.char, $.byte_string, $.byte,
      $.typed_literal, $.typed_text, $.boolean, $.unit, $.lambda_expression, $.block, $.collection, $.typed_collection,
      $.implicit_parameter, $.pipeline_topic, $.partial_hole,
    ),

    variant_shorthand: $ => seq(
      '.',
      field('name', $._identifier),
      optional(field('type_arguments', $.type_arguments)),
      optional(field('arguments', $.argument_list)),
    ),

    pipeline_expression: $ => prec.right(seq(
      field('left', $._primary_expression),
      repeat1(seq('|>', field('stage', $._value_expression))),
    )),

    // Same chaining shape as `|>`, at the same expression layer. The two
    // operators do not mix in one chain; group with a block if both are needed.
    composition_expression: $ => prec.right(seq(
      field('left', $._primary_expression),
      repeat1(seq('>>', field('stage', $._value_expression))),
    )),

    field_expression: $ => prec.left(1, seq(
      field('base', $._primary_expression), '.', field('name', $._identifier),
    )),

    field_construction: $ => seq('Self', '{', commaList($.argument), '}'),

    if_expression: $ => prec.right(seq(
      'if', field('condition', choice($.binding_condition, $._if_condition)), field('then', $.block),
      optional(seq('else', field('else', choice($.block, $.if_expression)))),
    )),

    for_statement: $ => prec(1, seq(
      optional(seq(field('label', $._identifier), ':')),
      'for', field('pattern', $.pattern), 'in', field('iterable', $._if_condition),
      field('body', $.block),
    )),

    while_statement: $ => prec(1, seq(
      optional(seq(field('label', $._identifier), ':')),
      'while', field('condition', choice($.binding_condition, $._if_condition)),
      field('body', $.block),
    )),

    defer_statement: $ => prec(1, seq('defer', field('body', $.defer_block))),

    defer_block: $ => seq(
      '{', optional(seq(field('exit', $._identifier), '->')),
      repeat($._statement), optional(field('tail', $._expression)), '}',
    ),

    jump_expression: $ => prec.right(1, choice(
      seq(field('kind', choice('return', 'give')), optional(field('value', $._expression))),
      seq(field('kind', choice('break', 'continue')), optional(field('label', $._identifier))),
    )),

    binding_condition: $ => seq(
      'let', field('pattern', $.pattern), '=', field('value', $._if_condition),
    ),

    match_expression: $ => prec(1, seq(
      'match', field('scrutinee', $._if_condition), '{',
      optional(seq(nonemptyCommaList($.match_arm), optional(','))), '}',
    )),

    match_arm: $ => seq(
      repeat($._outer_annotation),
      field('pattern', $.pattern), optional(seq('if', field('guard', $._if_condition))),
      optional(seq(field('arrow', '->'), optional(field('value', $._expression)))),
    ),

    pattern: $ => prec.right(seq(
      field('value', choice($._identifier, ...patternForms($))),
      optional(patternAlias($)),
    )),

    destructuring_pattern: $ => prec.right(choice(
      seq(field('value', choice(...patternForms($))), optional(patternAlias($))),
      seq(field('value', $._identifier), patternAlias($)),
    )),

    // Keep unfinished paths and payloads attached to their arm while editing.
    pattern_path: $ => prec.right(seq(
      $._identifier, repeat(seq('::', $._identifier)), '::', optional(field('member', $._identifier)),
    )),

    constructor_pattern: $ => prec.right(choice(
      seq(field('dot', '.'), optional(field('name', $._identifier)),
        optional(field('arguments', $.pattern_arguments))),
      seq(field('name', choice($._identifier, $.pattern_path)),
        field('arguments', $.pattern_arguments)),
    )),

    pattern_arguments: $ => prec.right(seq('(', optional(choice(
      field('rest', '..'),
      seq(optional(field('missing_first', ',')), nonemptyCommaList($.pattern_argument),
        optional(seq(',', optional(field('rest', '..'))))),
    )), optional(field('close', ')')))),

    pattern_argument: $ => prec.right(choice(
      seq(field('label', $._identifier), ':', optional(field('pattern', $.pattern))),
      field('pattern', $.pattern),
    )),

    call_expression: $ => prec(2, seq(
      field('callee', choice($._identifier, $.qualified_name, 'Self', $.field_expression)),
      optional(field('type_arguments', $.type_arguments)),
      field('arguments', $.argument_list),
    )),

    trailing_call: $ => prec(3, seq(
      field('callee', choice($._identifier, $.qualified_name, $.field_expression, $.call_expression)),
      optional(field('type_arguments', $.type_arguments)),
      field('trailing_lambda', choice($.lambda_expression, $.block)),
    )),

    argument_list: $ => seq('(', optional(commaList1($.argument)), field('close', ')')),

    argument: $ => prec(1, seq(
      optional(seq(field('label', choice($._identifier, 'when', 'as')), ':')),
      field('value', choice($._expression, $.reference_argument)),
    )),

    reference_argument: $ => seq('&', field('target', $._expression)),

    implicit_parameter: _ => /\$[0-9]+/,
    pipeline_topic: _ => '$$',
    partial_hole: _ => '$',

    _identifier: $ => choice($.identifier, alias($.reserved_keyword, $.identifier)),
    // Retain these tokens in recovered identifier positions so diagnostics can
    // name the invalid word without disturbing the surrounding declaration.
    reserved_keyword: _ => choice(
      'match', 'for', 'in', 'while', 'break', 'continue', 'return', 'give',
      'defer', 'trait', 'effect', 'effects', 'suspend', 'when', 'as',
    ),
    identifier: _ => /[a-zA-Z_][a-zA-Z_0-9]*/,
    integer: _ => /-?(0[xX][0-9a-fA-F](_?[0-9a-fA-F])*|0[bB][01](_?[01])*|0[oO][0-7](_?[0-7])*|[0-9](_?[0-9])*)/,
    float: _ => /-?[0-9](_?[0-9])*(\.[0-9](_?[0-9])*([eE][+-]?[0-9](_?[0-9])*)?|[eE][+-]?[0-9](_?[0-9])*)/,
    // One delimiter is one line and three are many; the scanner tells them apart.
    string: $ => seq($._string_start, repeat(choice($.string_content, $.escape_sequence, $.interpolation)), $._string_end),
    // `\(value, label: x)`: the value and labeled arguments, in the grammar of call arguments.
    interpolation: $ => seq(
      field('open', alias($._interpolation_start, '\\(')),
      optional(commaList1($.argument)),
      field('close', ')'),
    ),
    byte_string: $ => choice(
      seq($._byte_string_start, repeat(choice($.string_content, $.escape_sequence)), $._string_end),
      $._raw_byte_string,
    ),

    collection: $ => seq('[', optional(choice(
      field('empty_entries', ':'),
      seq(nonemptyCommaList($.entry), optional(',')),
      seq(nonemptyCommaList($._expression), optional(',')),
    )), ']'),
    entry: $ => seq(field('key', $._expression), ':', field('value', $._expression)),
    typed_collection: $ => seq(field('type', $.type_name), field('value', $.collection)),
    typed_text: $ => seq(field('type', $.type_name), field('value', choice($.string, $.raw_string, $.byte_string))),
    unit: _ => seq('(', ')'),
    boolean: _ => choice('true', 'false'),
    // Four or more slashes remain an ordinary comment.
    comment: _ => token(seq('//', optional(choice(/[^/\r\n][^\r\n]*/, /\/\/[^\r\n]*/)))),
    doc_comment: $ => prec.right(repeat1($.doc_comment_line)),
    doc_comment_line: _ => token(seq('///', optional(/[^/\r\n][^\r\n]*/))),
  },
});

function patternForms($) {
  return ['_', $.pattern_path, $.integer, $.string, $.raw_string, $.boolean, $.unit, $.constructor_pattern];
}

function patternAlias($) {
  return seq('as', field('binding', $._identifier));
}

function commaList(rule) {
  return optional(nonemptyCommaList(rule));
}

function nonemptyCommaList(rule) {
  return seq(rule, repeat(seq(',', rule)));
}

function commaList1(rule) {
  return seq(rule, repeat(seq(',', rule)), optional(','));
}
