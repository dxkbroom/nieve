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
(integer) @number
(type_name) @type
(struct_declaration name: (identifier) @type)
(struct_field name: (identifier) @property)
(boolean) @keyword
(type_parameters (identifier) @type)
(function_declaration name: (identifier) @function)
(call_expression callee: (identifier) @function.call)
(parameter binding: (identifier) @variable.parameter)
