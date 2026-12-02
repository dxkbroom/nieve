"function" @keyword.function
"let" @keyword
"var" @keyword
"const" @keyword
"struct" @keyword
"init" @keyword
"throws" @keyword
"if" @keyword
"else" @keyword
"Self" @type
"pub" @keyword
["scope" "import" "members" "types"] @keyword
(comment) @comment
[(integer) (float)] @number
(string) @string
["impl" "for" "type"] @keyword
(numeric_literal type: (identifier) @type)
(collection_impl trait: (identifier) @type target: (identifier) @type)
(type_name name: (identifier) @type)
(struct_declaration name: (identifier) @type)
(struct_field name: (identifier) @property)
(boolean) @keyword
(type_parameters (identifier) @type)
(function_declaration name: (identifier) @function)
(call_expression callee: (identifier) @function.call)
(parameter binding: (identifier) @variable.parameter)
