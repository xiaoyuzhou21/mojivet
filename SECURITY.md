# Security Policy

`mojivet` audits CSV files for formula injection and data-damage risks,
so its own security and privacy behaviour is part of the product.

## Reporting a vulnerability

Please report security issues privately through GitHub's private
vulnerability reporting for this repository
(<https://github.com/xiaoyuzhou21/mojivet/security/advisories/new>),
rather than opening a public issue.

**Never attach a real CSV with personal data** （身份证号、银行卡号、手机号）
to a report — public or private. Create a minimal synthetic file with
invented numbers that reproduces the problem, like the samples in
[`examples/`](examples/).

Please include, where possible:

- the `mojivet` version or commit;
- the command you ran and the exit code;
- a synthetic reproducer, if you have one.

You can expect an acknowledgement and, once a fix is ready, a
coordinated disclosure with credit unless you prefer otherwise. This is
a small personal project; reports are handled on a best-effort basis.

## Supported versions

| Version | Supported |
| --- | --- |
| Latest release | Yes |
| Older releases | No |

## Security and privacy guarantees

These are invariants; a violation of any of them is a security bug:

1. **No echo of sensitive values.** Human, JSON and MCP reports contain
   row, column, finding type and a masked preview only. A full long
   number must never appear in output, error messages, or logs.
2. **`check` is read-only.** It never modifies the input or writes
   anywhere. `fix` refuses to overwrite its input in place.
3. **No network access.** `mojivet` makes no network requests.
4. **No execution of cell content.** Formula-like cells are detected
   textually; nothing in a checked file is ever executed or fetched.
5. **No invented data.** Values already damaged (scientific notation,
   baked-in mojibake) are reported as unfixable, never "repaired" by
   guessing digits.

## Out of scope

- `mojivet` is not an antivirus and does not judge whether a file is
  malicious in general; it checks the CSV risks listed in the README.
- Formula-injection coverage is the `=` `+` `-` `@` prefixes; other
  spreadsheet attack surfaces (external links, DDE in other formats,
  `.xlsx` content) are out of scope.
- GBK vs Big5 detection is heuristic and can mislabel short files;
  that is a documented limitation, not a vulnerability — unless a
  crafted file makes it crash or leak data.
