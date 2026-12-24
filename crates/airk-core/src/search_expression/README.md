# Search expressions

Decision 193 defines the optional search expression preview. Core decodes a
UTF-8 expression into the query, match mode, kind and filters of a native
search. Callers supply order, page and detail separately. The formatter checks
that the parser returns those same fields, including the order within each
filter list. Neither operation reads an index or changes an evidence request
format.

The browser and editor use `airk.search-expression/1`. Core owns its request,
reply, error offsets and vocabulary. Ranges are zero-based, half-open UTF-8
byte ranges. Error guidance contains no submitted text. Format errors
identify the affected field where possible.

Run the `search_expression` Core tests to verify the parser and formatter,
including their schema and cases in `packages/contracts-gen`. To regenerate
those two JSON files, set `AIRK_WRITE_CONTRACT_SCHEMA=1` when running the
`search_expression::schema` tests. Then run
`python -B scripts/dev/contract_types.py search_expression --write` to
regenerate the TypeScript bindings and suggestion vocabulary.
