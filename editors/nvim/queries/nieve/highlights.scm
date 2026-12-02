"function" @keyword.function
"let" @keyword
(comment) @comment
(integer) @number
(type_name) @type
(function_declaration name: (identifier) @function)
(call_expression callee: (identifier) @function.call)
(parameter binding: (identifier) @variable.parameter)
