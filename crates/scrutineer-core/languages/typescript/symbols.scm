(function_declaration
  name: (identifier) @symbol.name
  parameters: (formal_parameters) @symbol.params
  return_type: (type_annotation)? @symbol.return_type
  body: (statement_block) @symbol.body) @symbol.function

(method_definition
  name: (property_identifier) @symbol.name
  parameters: (formal_parameters) @symbol.params
  return_type: (type_annotation)? @symbol.return_type
  body: (statement_block) @symbol.body) @symbol.method

(class_declaration
  name: (type_identifier) @symbol.name) @symbol.type_def

(interface_declaration
  name: (type_identifier) @symbol.name) @symbol.type_def

(import_statement) @symbol.import_decl
