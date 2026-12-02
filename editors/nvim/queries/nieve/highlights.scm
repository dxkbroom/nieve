"function" @keyword.function
"let" @keyword
"pub" @keyword
["scope" "import" "members"] @keyword
(comment) @comment
(integer) @number
(type_name) @type
(type_parameters (identifier) @type)
(function_declaration name: (identifier) @function)
(call_expression callee: (identifier) @function.call)
(parameter binding: (identifier) @variable.parameter)
