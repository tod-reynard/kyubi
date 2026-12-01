# Research: relative `$schema` paths in JSONC (2026-12-01)

> Research record made on 2026-12-01 for
> [Q46](../open-questions.md#settled-by-a-test-or-prototype). It is kept
> as evidence and is not maintained.

## Question

Does VS Code's JSON language service resolve a relative `"$schema"` path
in a JSONC settings file from the file's own location? kyubi writes
relative paths so no file carries an absolute path containing a username
([configuration.md](../configuration.md#how-each-format-references-its-schema)).

## Answer

Yes, in VS Code. The library resolves a relative value against the
document's URI only through a hook its host supplies, and VS Code's JSON
language server supplies one that resolves from the document's
directory. `./schemas/x`, a bare `schemas/x` and `../../schemas/x` all
resolve. A host that passes no hook does not resolve relative values.

## Evidence

**Library source** (read, `vscode-json-languageservice` 6.0.0-next.3,
the npm `latest` tag on 2026-12-01, published 2026-08-21, MIT;
`lib/esm/services/jsonSchemaService.js`, `getSchemaFromProperty`). For a
root object's `$schema` string without a URI scheme, the service calls
`this.contextService.resolveRelativePath(schemaId, resource)`, where
`resource` is the document URI, and only when `contextService` exists;
otherwise the value is used as it is.

**VS Code's server** (read,
`extensions/json-language-features/server/src/jsonServer.ts` on
`microsoft/vscode` `main`, last changed by commit `91b02ef` on
2026-04-13). It passes this `workspaceContext` to the service:

```ts
resolveRelativePath: (relativePath: string, resource: string) => {
    const base = resource.substring(0, resource.lastIndexOf('/') + 1);
    return Utils.resolvePath(URI.parse(base), relativePath).toString();
}
```

**Test** (run 2026-12-01 on Windows with Node 26.13.0). The library was
installed with `npm install --ignore-scripts` into a scratch directory,
and a script created the service with the server's context above and a
schema request service serving one schema whose
`privacy.receipts.public` is a boolean. Each document set that key to
`"yes"`; "schema applied" means the type error appeared. The URIs are
synthetic.

| Document | `$schema` | Context | Requested URI | Schema applied |
|---|---|---|---|---|
| `file:///cfg/settings.jsonc` | `./schemas/application.schema.json` | VS Code's | `file:///cfg/schemas/application.schema.json` | yes |
| `file:///cfg/settings.jsonc` | `schemas/application.schema.json` | VS Code's | `file:///cfg/schemas/application.schema.json` | yes |
| `file:///cfg/profiles/work/settings.jsonc` | `../../schemas/profile.schema.json` | VS Code's | `file:///cfg/schemas/profile.schema.json` | yes |
| `file:///cfg/settings.jsonc` | `./schemas/application.schema.json` | none | `file:///./schemas/application.schema.json` | no |

## Not checked

- The VS Code application itself: the test ran the library with the
  server's resolution function copied from source, not the editor. How
  VS Code's client then reads a `file:` schema URI was not read.
- Other editors and language servers (Zed, JetBrains, Helix with
  `vscode-json-language-server`, Neovim). Each depends on whether its
  host passes a workspace context; this record says nothing about them.
- The YAML and TOML references, whose relative-path rules come from the
  yaml-language-server and Taplo documentation that configuration.md
  cites.
