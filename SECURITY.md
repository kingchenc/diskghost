# Security

## Reporting a hole

Please report it privately, not in an issue: on GitHub, under
[Security → Report a vulnerability](https://github.com/kingchenc/diskghost/security/advisories/new).
Only the maintainer sees it there, and the talk about it stays in that report until
a mended version is out.

What helps: the version (`diskghost --version`), the system, what an attacker can
do, and the steps that show it.

Of special weight here is anything that

- deletes, moves or changes a file other than the one the user agreed to,
- gets more rights than the user has, by the helper on Windows that reads the NTFS
  file table as administrator,
- lets the name or the content of a file run code, in the app's window or the terminal.

## Versions

Only the newest release is mended. Fixes are not carried back to older ones;
updating is the way to get them.
