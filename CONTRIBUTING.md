# Contributing

## Changes

Each change comes as a pull request. The checks must pass before a merge. Each commit has
a `Signed-off-by` line, from `git commit -s`.

## Commit messages

The first line follows Conventional Commits, with 72 characters or fewer.
The body has a line that names the rules that the change touches:

```text
feat(text): add the range functions

Refs: D8, D654
```

`docs/decisions.toml` gives the numbers of the rules. A change to a check
must name the rule of the check.

## Local hooks

```bash
just hooks
```

The `commit-msg` hook checks each message. The `pre-push` hook runs
`just quick`.

## Proofs

A new proof needs a line in `VERIFICATION.md` that gives its specification
in plain English. An `assume` or an `external_body` needs a line in the
table of holes, with a reason.
