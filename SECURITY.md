# Security policy

## Report a vulnerability

Please report privately through GitHub: https://github.com/BankkRoll/RawByte/security/advisories/new

Do not open a public issue, and do not include real target data or live credentials.

Include what you can:

- The version or commit and your system
- What an attacker needs and what they gain
- Steps to reproduce, using a test target
- Whether anyone else knows about it

## What happens next

| Step | Target |
| --- | --- |
| Confirm receipt | 3 days |
| First assessment | 7 days |
| Fix for a critical issue | 14 days |
| Fix for a high issue | 30 days |
| Public advisory | With the fixed release |

1. A maintainer confirms the report and assigns a severity.
2. The fix is prepared in a private advisory fork, with a test that fails without it.
3. The fixed release and advisory are published together. You are credited unless you prefer otherwise.
4. If a target date cannot be met, you are told why and given a new one.

## What we most want to hear about

- Traffic leaving the confirmed scope, or continuing after Stop
- Actions running without the required approval
- Escape from the pack, script or tool sandbox
- Secrets in logs, prompts, exports or errors
- Target content running code in the interface
- Another program, website or MCP client controlling the engine
- Problems with updates, signing or the local certificate authority

These are known limits: a program running as the same user with debugging rights, an administrator, or a compromised operating system can bypass local protections. Raw captured traffic contains live secrets by design.

Weaknesses in the deliberately vulnerable apps under `labs/` are not vulnerabilities.

## Good-faith research

We will not take action against anyone who tests their own copy of Rawbyte in good faith, avoids harm to others, and gives us reasonable time to fix a problem before publishing it.

## Supported versions

The latest release receives security fixes. Update to it before you report a problem, if you can.
