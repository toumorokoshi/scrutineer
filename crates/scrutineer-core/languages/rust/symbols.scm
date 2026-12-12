(function_item
  name: (identifier) @symbol.name
  parameters: (parameters) @symbol.params
  return_type: (_)? @symbol.return_type
  body: (block) @symbol.body) @symbol.function

(struct_item
  name: (type_identifier) @symbol.name) @symbol.type_def

(enum_item
  name: (type_identifier) @symbol.name) @symbol.type_def

(trait_item
  name: (type_identifier) @symbol.name) @symbol.type_def

(use_declaration) @symbol.import_decl
