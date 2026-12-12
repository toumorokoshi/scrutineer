(function_definition
  name: (identifier) @symbol.name
  parameters: (parameters) @symbol.params
  return_type: (type)? @symbol.return_type
  body: (block) @symbol.body) @symbol.function

(class_definition
  name: (identifier) @symbol.name) @symbol.type_def

(import_statement) @symbol.import_decl

(import_from_statement) @symbol.import_decl
