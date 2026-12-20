"function" @keyword.function
["attribute" "literal" "loader" "searcher"] @keyword.function
"let" @keyword
"var" @keyword
"const" @keyword
"struct" @keyword
"enum" @keyword
"init" @keyword
"throws" @keyword
"if" @keyword
"else" @keyword
["match" "in" "while" "break" "continue" "return" "give" "defer"
 "trait" "effect" "effects" "suspend" "when"] @keyword
(unit) @constant.builtin
"Self" @type
"pub" @keyword
[(comment) (doc_comment_line)] @comment
[(integer) (float)] @number
[(string) (raw_string) (byte_string)] @string
[(char) (byte)] @character
(escape_sequence) @string.escape
; The code inside an interpolation is not string text; its delimiters are punctuation.
(interpolation) @none
(interpolation open: _ @punctuation.special close: _ @punctuation.special)
["impl" "for" "type"] @keyword
(typed_literal target: [(identifier) (qualified_name)] @type)
(type_name name: (identifier) @type)
(struct_declaration name: (identifier) @type)
(struct_field name: (identifier) @property)
(enum_declaration name: (identifier) @type)
(enum_variant name: (identifier) @type)
(enum_field name: (identifier) @property)
(boolean) @keyword
(type_parameters (identifier) @type)
(effect_parameter name: (identifier) @type)
(effect_application operator: (identifier) @function.builtin operand: (identifier) @type)
(function_declaration name: (identifier) @function)
"self" @variable.parameter
(inherent_impl (type_name name: [(identifier) (qualified_name)] @type))
(call_expression callee: (identifier) @function.call)
(call_expression callee: (field_expression name: (identifier) @function.call))
(parameter binding: (identifier) @variable.parameter)
"operation" @keyword
"diagnostic" @keyword
"requirement" @keyword
"requires" @keyword
["|>" ">>" "|" "->" "&"] @operator
(implicit_parameter) @variable.parameter
(partial_hole) @operator
(pipeline_topic) @operator
(pipeline_expression stage: (identifier) @function.call)
(pipeline_expression stage: (qualified_name) @function.call)
(composition_expression left: (identifier) @function.call)
(composition_expression left: (qualified_name) @function.call)
(composition_expression stage: (identifier) @function.call)
(composition_expression stage: (qualified_name) @function.call)
(lambda_parameter binding: (identifier) @variable.parameter)
(argument label: _ @variable.parameter)
((argument label: (identifier) value: (identifier) @keyword)
  (#eq? @keyword "default"))
(operation_declaration name: (identifier) @function)
(requirement_declaration name: (identifier) @function)
(required name: [(identifier) (qualified_name)] @function)
(type_declaration name: (identifier) @type)
[(annotation name: (module_path) @attribute) (inner_annotation name: (module_path) @attribute)]
(call_expression callee: (qualified_name) @function.call)
(variant_shorthand name: (identifier) @type)
(constructor_pattern name: [(identifier) (pattern_path)] @type)
(pattern_argument label: (identifier) @property)

(for_statement label: (identifier) @label)
(while_statement label: (identifier) @label)
(jump_expression label: (identifier) @label)

(trait_declaration name: (identifier) @type.interface)
(attribute_declaration name: (identifier) @function)
(impl_declaration subject: (type_name name: [(identifier) (qualified_name)] @type.interface))
(trait_method name: (identifier) @function)
(associated_type_declaration name: (identifier) @type)

((type_name name: (identifier) @type.interface)
  (#any-of? @type.interface "Collection" "List" "Set" "Map" "Iterable" "Iterator" "FromElements" "FromEntries")
  (#set! priority 105))
