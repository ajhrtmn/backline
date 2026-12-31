# Code signing policy

**Today, no build of Backline is signed,** and none is planned unless it becomes
necessary. This is the policy that would hold. Free code signing provided by
[SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/).

## What is signed

Only release builds of Backline produced by this repository's GitHub Actions
release workflow (`.github/workflows/release.yml`) from a tagged commit on
`main`. Nothing built on a personal machine is signed. Third-party components
are signed only as part of Backline's own binaries; we never sign software we
did not build from this repository.

## Team roles

| Role | Who |
|---|---|
| Committers and reviewers | [AJ Hartman](https://github.com/ajhrtmn) |
| Approvers (approve each signing request) | [AJ Hartman](https://github.com/ajhrtmn) |

All team members use multi-factor authentication on GitHub and SignPath.

## Privacy

This program will not transfer any information to other networked systems
unless specifically requested by the user or the person installing or operating
it. Collaboration (sync server, invites, comments) and the web companion
connect only when you turn them on, and only to the server you choose. Crash
reports stay on your computer; nothing is uploaded.

## Installing and removing

Backline is a folder you unzip and changes nothing about your system. To remove
it, delete that folder, and `%APPDATA%\Backline` for its settings, logs and
crash reports. Your songs are wherever you saved them.

## Reporting a problem

If you find a signed binary that wasn't built from this repository, or think
signing was misused, open an issue or contact the maintainer through GitHub.
