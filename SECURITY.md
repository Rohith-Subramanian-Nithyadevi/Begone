# Security policy

## Supported versions

Only the latest release gets fixes. Begone checks for updates itself
(Settings → Updates), and every release is listed on the
[releases page](https://github.com/Rohith-Subramanian-Nithyadevi/Begone/releases).

## Reporting a vulnerability

Please don't open a public issue. Use
[**Report a vulnerability**](https://github.com/Rohith-Subramanian-Nithyadevi/Begone/security/advisories/new)
on the Security tab, which only the maintainer can see. Say what the problem is, how to
reproduce it, and what an attacker could do with it.

You'll get an answer within a week. Once a fix is released, the advisory is published
and you're credited unless you'd rather not be.

## What Begone does that matters for security

- It reads launch history (Prefetch, UserAssist, activity records) and folder sizes
  locally. Nothing is uploaded; the only network requests are the update check and
  download from GitHub.
- Updates are checked against the release's `SHA256SUMS.txt` before anything is replaced.
- It moves files only when you choose them, into a holding area they can be put back from.
